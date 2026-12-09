"""Camp Dunav adapter: WordPress pages first, sitemap/HTML fallback."""
import json
import re
import urllib.parse
from .common import Findings, Page, EvidenceHTML, contacts, discover_html, localized_amount, safe_url, positive_statement

PROVIDER = 'camp_dunav'
HOST = 'campdunav.com'
HOMEPAGE = 'https://www.campdunav.com/'
OSM_ID = 'way/532336249'


def discover(fetcher):
    # Sitemap discovery is attempted even when WordPress pages are available.
    pages = discover_html(fetcher, HOMEPAGE, HOMEPAGE + 'wp-sitemap.xml', ('usluge', 'cenovnik', 'kontakt', 'o-nama'))
    payload = fetcher.get(HOMEPAGE + 'wp-json/wp/v2/pages?per_page=20&_fields=link,content')
    if payload:
        try:
            entries = json.loads(payload)
            if isinstance(entries, list):
                for entry in entries[:20]:
                    url = entry.get('link', '')
                    body = entry.get('content', {}).get('rendered')
                    if safe_url(url, HOST) and isinstance(body, str) and any(path in urllib.parse.urlsplit(url).path for path in ('usluge', 'cenovnik', 'kontakt', 'o-nama')):
                        # Prefer API content without duplicated theme/footer text.
                        pages = [page for page in pages if page.url.rstrip('/') != url.rstrip('/')]
                        pages.append(Page(url, body, fetcher.timestamp))
        except (ValueError, TypeError, AttributeError):
            fetcher.diagnostics.append({'url': HOMEPAGE + 'wp-json/wp/v2/pages', 'status': 'invalid_wordpress_payload'})
    return pages


def extract(pages, timestamp):
    findings = Findings(timestamp)
    for page in pages:
        contacts(findings, page)
        for line in page.lines:
            folded = line.casefold()
            explicit = (
                ('has_wifi', 'Wi-Fi', r'besplat(?:an|ni)\s+wi[\s-]?fi'),
                ('has_electricity', 'Struja', r'pristupom električnoj energiji|priključcima za struju|električni priključak'),
                ('is_pet_friendly', 'Kućni ljubimci', r'ljubimci su dobrodošli|pet[ -]friendly.*dobrodoš'),
                ('laundry', 'Pranje veša', r'potpuno opremljena vešernica|veš mašina|mašina za sušenje'),
                ('restaurant', 'Restoran', r'kamp ima restoran'),
                ('kitchen', 'Kuhinja', r'potpuno opremljena kuhinja'),
                ('bungalows', 'Bungalovi', r'smeštaj u bungalovima|bungalovi:.*opremljeni'),
                ('barbecue', 'Roštilj', r'ima mesta za roštiljanje'),
                ('tent_rental', 'Iznajmljivanje šatora', r'iznajmljujemo šatore|nudimo iznajmljivanje šatora'),
            )
            for key, label, pattern in explicit:
                if positive_statement(pattern, line):
                    findings.fact(page, key, label, line, line, True)
            if re.search(r'\bne (?:iznajmljujemo šatore|nudimo iznajmljivanje šatora)\b', folded):
                findings.fact(page, 'tent_rental', 'Iznajmljivanje šatora', line, line, False)
            if re.search(r'kamp je otvoren.*sezoni', folded):
                findings.fact(page, 'season', 'Sezona rada', line, line)
            if any(term in folded for term in ('cenovnik se primenjuje', 'pdv', 'boravišna taksa')):
                findings.fact(page, 'pricing_terms', 'Uslovi cenovnika', line, line)
        # A table row keeps each exact description attached to its own price.
        for row_html in re.findall(r'<tr\b[^>]*>(.*?)</tr>', page.html, re.I | re.S):
            parser = EvidenceHTML()
            parser.feed(row_html)
            row = parser.lines()
            if len(row) != 2:
                continue
            match = re.fullmatch(r'([\d., ]+)\s*RSD', row[1], re.I)
            if not match:
                continue
            description = row[0]
            folded = description.casefold()
            unit = 'dnevno' if 'dnevno' in folded else ('1 ciklus' if '1 ciklus' in folded else ('prenoćište za dve osobe' if 'prenoćište za dve osobe' in folded else None))
            findings.price(page, description, localized_amount(match[1]), 'RSD', unit, ' | '.join(row))
    return findings.document
