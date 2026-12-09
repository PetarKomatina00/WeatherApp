"""HTML evidence extraction and a polite fetcher restricted to two official sites."""
import json
import re
import time
import urllib.error
import urllib.parse
import urllib.request
import urllib.robotparser
import xml.etree.ElementTree as ET
from dataclasses import dataclass
from html import unescape
from html.parser import HTMLParser

USER_AGENT = 'WeatherAppCampsiteCrawler/1.0'
MAX_BYTES = 2_000_000
MAX_REQUESTS = 18
ALLOWED_HOSTS = {'campdunav.com', 'campingbelgradeavala.com'}


def safe_url(url, expected_host=None):
    try:
        parts = urllib.parse.urlsplit(url)
        host = (parts.hostname or '').lower().removeprefix('www.')
        if (parts.scheme != 'https' or host not in ALLOWED_HOSTS or
                parts.username or parts.password or parts.port not in (None, 443) or
                (expected_host and host != expected_host)):
            return False
        return True
    except ValueError:
        return False


class OfficialRedirects(urllib.request.HTTPRedirectHandler):
    def __init__(self, host):
        self.host = host
        self.count = 0

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        self.count += 1
        if self.count > 5 or not safe_url(newurl, self.host):
            raise ValueError('Redirect outside the official website or too many redirects')
        return super().redirect_request(req, fp, code, msg, headers, newurl)


@dataclass
class Page:
    url: str
    html: str
    fetched_at: str

    @property
    def lines(self):
        parser = EvidenceHTML()
        parser.feed(self.html)
        return parser.lines()


class EvidenceHTML(HTMLParser):
    """Retain text boundaries; ignore scripts, styles, comments and hidden content."""
    BLOCKS = {'p', 'div', 'li', 'tr', 'td', 'th', 'br', 'h1', 'h2', 'h3', 'h4', 'section'}

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.text = []
        self.links = []
        self.stack = []

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        hidden = tag in ('script', 'style', 'noscript', 'template') or 'hidden' in attrs or attrs.get('aria-hidden') == 'true'
        if tag not in ('br', 'img', 'hr', 'input', 'meta', 'link', 'source', 'wbr'):
            self.stack.append((tag, hidden))
        if not any(h for _, h in self.stack):
            if tag in self.BLOCKS:
                self.text.append('\n')
            if tag == 'a' and attrs.get('href'):
                self.links.append(attrs['href'])

    def handle_endtag(self, tag):
        for index in range(len(self.stack) - 1, -1, -1):
            if self.stack[index][0] == tag:
                del self.stack[index:]
                break
        if tag in self.BLOCKS:
            self.text.append('\n')

    def handle_data(self, data):
        if not any(h for _, h in self.stack):
            self.text.append(data)

    def lines(self):
        return [line for raw in ''.join(self.text).splitlines() if (line := ' '.join(raw.split()))]


class Fetcher:
    def __init__(self, host, timestamp, delay=1.0):
        self.host = host
        self.timestamp = timestamp
        self.delay = max(1.0, delay)
        self.last_request = 0.0
        self.count = 0
        self.cache = {}
        self.diagnostics = []
        self.robot = None
        self.redirects = OfficialRedirects(host)
        self.opener = urllib.request.build_opener(self.redirects)

    def _get(self, url):
        if not safe_url(url, self.host):
            raise ValueError('URL outside the allowed official site')
        if self.count >= MAX_REQUESTS:
            raise ValueError('Per-site request limit reached')
        time.sleep(max(0, self.delay - (time.monotonic() - self.last_request)))
        self.count += 1
        self.last_request = time.monotonic()
        self.redirects.count = 0
        request = urllib.request.Request(url, headers={'User-Agent': USER_AGENT, 'Accept': 'text/html,application/json,application/xml,text/plain'})
        with self.opener.open(request, timeout=20) as response:
            if not safe_url(response.url, self.host):
                raise ValueError('Response outside the allowed official site')
            payload = response.read(MAX_BYTES + 1)
            if len(payload) > MAX_BYTES:
                raise ValueError('Response exceeds size limit')
            encoding = response.headers.get_content_charset() or 'utf-8'
            return payload.decode(encoding, errors='replace')

    def initialize_robots(self, homepage):
        robots_url = urllib.parse.urljoin(homepage, '/robots.txt')
        try:
            content = self._get(robots_url)
        except urllib.error.HTTPError as error:
            if error.code != 404:
                raise RuntimeError('Cannot verify robots.txt; site crawl aborted') from None
            content = ''
        except (OSError, ValueError):
            raise RuntimeError('Cannot verify robots.txt; site crawl aborted') from None
        self.robot = urllib.robotparser.RobotFileParser()
        self.robot.parse(content.splitlines())
        self.delay = max(self.delay, self.robot.crawl_delay(USER_AGENT) or 0)

    def get(self, url):
        if not safe_url(url, self.host):
            return None
        if self.robot is None:
            raise RuntimeError('robots.txt must be checked before crawling')
        if not self.robot.can_fetch(USER_AGENT, url):
            self.diagnostics.append({'url': url, 'status': 'robots_disallowed'})
            return None
        if url in self.cache:
            return self.cache[url]
        try:
            content = self._get(url)
        except (OSError, ValueError) as error:
            # URLs contain no credentials; never print response bodies or environment.
            self.diagnostics.append({'url': url, 'status': type(error).__name__})
            self.cache[url] = None
            return None
        self.cache[url] = content
        return content


def sitemap_pages(fetcher, url, depth=0):
    if depth > 1:
        return []
    body = fetcher.get(url)
    if not body:
        return []
    try:
        root = ET.fromstring(body)
    except ET.ParseError:
        return []
    # Only sitemap loc entries, never image/video loc entries.
    namespace = '{http://www.sitemaps.org/schemas/sitemap/0.9}'
    tag = root.tag.removeprefix(namespace)
    children = root.findall(f'{namespace}sitemap/{namespace}loc' if tag == 'sitemapindex' else f'{namespace}url/{namespace}loc')
    urls = [item.text.strip() for item in children if item.text and safe_url(item.text.strip(), fetcher.host)]
    if tag == 'sitemapindex':
        result = []
        for child in urls[:4]:
            if 'page' in urllib.parse.urlsplit(child).path:
                result.extend(sitemap_pages(fetcher, child, depth + 1))
        return result
    return urls[:30]


def discover_html(fetcher, homepage, sitemap, hints):
    urls = sitemap_pages(fetcher, sitemap)
    home = fetcher.get(homepage)
    if home:
        parser = EvidenceHTML()
        parser.feed(home)
        urls.extend(urllib.parse.urljoin(homepage, link) for link in parser.links)
    pages = [Page(homepage, home, fetcher.timestamp)] if home else []
    seen = {homepage.rstrip('/')}
    for url in urls:
        parsed = urllib.parse.urlsplit(url)
        canonical = urllib.parse.urlunsplit((parsed.scheme, parsed.netloc, parsed.path, '', ''))
        if (canonical.rstrip('/') in seen or not safe_url(canonical, fetcher.host) or
                not any(hint in parsed.path.lower() for hint in hints)):
            continue
        seen.add(canonical.rstrip('/'))
        if len(pages) >= 6:
            break
        if body := fetcher.get(canonical):
            pages.append(Page(canonical, body, fetcher.timestamp))
    return pages


class Findings:
    def __init__(self, timestamp):
        self.document = {'fetched_at': timestamp, 'sources': [], 'facts': [], 'prices': []}
        self.seen_facts = set()
        self.seen_prices = set()

    def fact(self, page, key, label, value, evidence, confirmed=None):
        if not evidence.strip() or not value.strip():
            return
        marker = (key, value, evidence)
        if marker in self.seen_facts:
            return
        self.seen_facts.add(marker)
        self.document['facts'].append(dict(key=key, label=label, value=value, confirmed=confirmed,
            source_url=page.url, evidence=evidence, fetched_at=page.fetched_at))
        self.source(page.url)

    def source(self, url):
        if url not in self.document['sources']:
            self.document['sources'].append(url)

    def price(self, page, description, amount, currency, charging_unit, evidence):
        marker = (description, amount, currency, charging_unit)
        if marker in self.seen_prices:
            return
        self.seen_prices.add(marker)
        self.document['prices'].append(dict(description=description, amount=amount, currency=currency,
            charging_unit=charging_unit, source_url=page.url, evidence=evidence, fetched_at=page.fetched_at))
        self.source(page.url)


def contacts(findings, page):
    for line in page.lines:
        for email in re.findall(r'[A-Z0-9._%+\-]+@[A-Z0-9.\-]+\.[A-Z]{2,}', line, re.I):
            findings.fact(page, 'email', 'Email', email, line)
        for phone in re.findall(r'\+381(?:[ ()/-]*\d){8,10}', line):
            findings.fact(page, 'phone', 'Telefon', phone.strip(), line)


def localized_amount(value):
    value = value.replace(' ', '')
    if ',' in value:
        value = value.replace('.', '').replace(',', '.')
    elif re.fullmatch(r'\d{1,3}(?:\.\d{3})+', value):
        value = value.replace('.', '')
    return float(value)


def positive_statement(pattern, line):
    """Conservative context guard; unmatched/negated claims never become true."""
    for match in re.finditer(pattern, line.casefold()):
        prefix = line.casefold()[max(0, match.start() - 50):match.start()]
        if not re.search(r'\b(ne|nema|nemamo|nije|nisu|not|no|never|without|don.t)\b', prefix):
            return True
    return False
