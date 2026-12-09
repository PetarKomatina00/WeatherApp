"""Camping Belgrade Avala adapter for its public Cargo-generated HTML."""
import re
from .common import Findings, contacts, discover_html, positive_statement

PROVIDER = 'belgrade_avala'
HOST = 'campingbelgradeavala.com'
HOMEPAGE = 'https://www.campingbelgradeavala.com/'
OSM_ID = 'node/5901385006'


def discover(fetcher):
    return discover_html(fetcher, HOMEPAGE, HOMEPAGE + 'sitemap.xml', ('home', 'our-services', 'contact'))


def extract(pages, timestamp):
    findings = Findings(timestamp)
    for page in pages:
        contacts(findings, page)
        lines = page.lines
        overnight = next((line for line in lines if re.search(r'prices.*one overnight stay', line, re.I)), None)
        for line in lines:
            folded = line.casefold()
            explicit = (
                ('pool', 'Bazen', r'there is also a small swimming pool'),
                ('laundry', 'Pranje veša', r'using of washing machine\s*[–—-]'),
                ('has_electricity', 'Struja', r'^electricity (?:5a|17a)\s'),
                ('tent_rental', 'Iznajmljivanje šatora', r'we (?:offer|provide) tents for rent|we rent out tents'),
            )
            for key, label, pattern in explicit:
                if positive_statement(pattern, line):
                    findings.fact(page, key, label, line, line, True)
            if re.search(r'we (?:do not|don.t) (?:rent out tents|offer tents for rent)', folded):
                findings.fact(page, 'tent_rental', 'Iznajmljivanje šatora', line, line, False)
            if 'local restaurant' in folded:
                # A meal from a nearby restaurant does not confirm an on-site restaurant.
                findings.fact(page, 'meal_service', 'Ponuda obroka', line, line)
            if 'campsite is open from' in folded:
                findings.fact(page, 'season', 'Sezona rada', line, line)
            if 'tourist tax' in folded or 'prices are valid' in folded:
                findings.fact(page, 'pricing_terms', 'Uslovi cenovnika', line, line)
            match = re.fullmatch(r'(.+?)\s+[–—-]\s+(\d+(?:[.,]\d+)?)\s+euro', line, re.I)
            if match:
                description, amount = match.groups()
                monthly = 'one month' in description.casefold()
                unit = 'one month' if monthly else ('one overnight stay until 11:00 AM the next day' if overnight else None)
                evidence = line + (' | ' + overnight if overnight and not monthly else '')
                findings.price(page, description, float(amount.replace(',', '.')), 'EUR', unit, evidence)
    return findings.document
