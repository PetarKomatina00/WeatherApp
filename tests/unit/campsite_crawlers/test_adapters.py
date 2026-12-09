"""Deterministic snippets exercise parsing without hitting real sites."""
import copy
import json
import re
import unittest
from unittest.mock import patch
from scripts.campsite_crawlers import avala, dunav
from scripts.campsite_crawlers.common import (Fetcher, Findings, OfficialRedirects, Page,
    localized_amount, safe_url, sitemap_pages)
from scripts.campsite_crawlers.storage import sql_for, validate_result

NOW = '2026-12-08T13:00:00Z'


def result(adapter, document):
    return dict(provider=adapter.PROVIDER, osm_external_id=adapter.OSM_ID,
                official_url=adapter.HOMEPAGE, document=document)


class AdapterTests(unittest.TestCase):
    def test_dunav_prices_and_explicit_amenities_without_rental_inference(self):
        page = Page(dunav.HOMEPAGE + 'cenovnik/', '''<table>
<tr><td>Cena kampa po osobi - dnevno</td><td>800,00 RSD</td></tr>
<tr><td>Cena kampa za decu do 15 god. starosti – dnevno</td><td>400,00 RSD</td></tr>
<tr><td>Kamp prikolica, šator - dnevno</td><td>600,00 RSD</td></tr>
<tr><td>Automobil - dnevno</td><td>1.200 RSD</td></tr>
<tr><td>Veš mašina, mašina za sušenje (1 ciklus)</td><td>500,00 RSD</td></tr>
</table><p>Besplatan Wi-Fi</p><p>Vaši kućni ljubimci su dobrodošli</p>
<p>Kamp je otvoren 24h u sezoni (01. april – 31. oktobar)</p>
<p>POSEBNO SE PLAĆA BORAVIŠNA TAKSA 160,00 rsd.</p>''', NOW)
        doc = dunav.extract([page], NOW)
        validate_result(result(dunav, doc))
        self.assertEqual([p['amount'] for p in doc['prices']], [800, 400, 600, 1200, 500])
        self.assertEqual(doc['prices'][-1]['charging_unit'], '1 ciklus')
        self.assertTrue(any(f['key'] == 'has_wifi' and f['confirmed'] for f in doc['facts']))
        self.assertFalse(any(f['key'] in ('tent_rental', 'has_drinking_water') for f in doc['facts']))
        self.assertTrue(any(f['key'] == 'pricing_terms' for f in doc['facts']))

    def test_avala_prices_terms_pool_and_meals_not_onsite_restaurant(self):
        page = Page(avala.HOMEPAGE, '''<p>Adults – 9 euro</p><p>Children 3-10 years – 5 euro</p>
<p>Tent – 5 euro</p><p>Car – 3 euro</p><p>Using of washing machine – 4 euro</p>
<p>Parking place for a vehicle for one month - 50 euro</p>
<p>All the prices are valid for one overnight stay until 11:00 AM the next day.</p>
<p>There is also a small swimming pool, so our guests can refresh.</p>
<p>We can offer lunch or dinner from the local restaurant.</p>
<p>The Campsite is open from 1st of April until 1st of November.</p>''', NOW)
        doc = avala.extract([page], NOW)
        validate_result(result(avala, doc))
        self.assertEqual([p['amount'] for p in doc['prices']], [9, 5, 5, 3, 4, 50])
        self.assertEqual(doc['prices'][-1]['charging_unit'], 'one month')
        self.assertIn('one overnight stay', doc['prices'][0]['charging_unit'])
        self.assertFalse(any(f['key'] in ('restaurant', 'tent_rental') for f in doc['facts']))
        self.assertTrue(any(f['key'] == 'pool' and f['confirmed'] for f in doc['facts']))

    def test_negative_rental_cannot_confirm_required_condition(self):
        for text in ('Ne iznajmljujemo šatore.', 'Ne nudimo iznajmljivanje šatora.'):
            doc = dunav.extract([Page(dunav.HOMEPAGE, '<p>' + text + '</p>', NOW)], NOW)
            rental = [f for f in doc['facts'] if f['key'] == 'tent_rental']
            self.assertTrue(rental)
            self.assertTrue(all(f['confirmed'] is False for f in rental))
        doc = avala.extract([Page(avala.HOMEPAGE, '<p>We do not offer tents for rent.</p>', NOW)], NOW)
        self.assertFalse(any(f['key'] == 'tent_rental' and f['confirmed'] for f in doc['facts']))
        doc = dunav.extract([Page(dunav.HOMEPAGE, '<p>Naš kamp nema besplatan wifi.</p>', NOW)], NOW)
        self.assertFalse(any(f['key'] == 'has_wifi' and f['confirmed'] for f in doc['facts']))

    def test_missing_content_hidden_scripts_and_unconfirmed_values(self):
        page = Page(dunav.HOMEPAGE, '<script>iznajmljujemo šatore</script><div hidden>Besplatan Wi-Fi</div><p>Kamp ima mesta za šatore.</p>', NOW)
        doc = dunav.extract([page], NOW)
        self.assertEqual(doc['facts'], [])
        self.assertEqual(doc['prices'], [])
        with self.assertRaises(ValueError):
            validate_result(result(dunav, doc))
        finding = Findings(NOW)
        finding.fact(page, 'has_shower', 'Tuš', 'yes', '')
        self.assertEqual(finding.document['facts'], [])

    def test_only_official_https_sources_and_redirects(self):
        for url in ('http://campdunav.com/', 'https://campdunav.com.evil.test/',
                    'https://campdunav.com@127.0.0.1/', 'https://campdunav.com:444/',
                    'file:///etc/passwd', 'https://127.0.0.1/'):
            self.assertFalse(safe_url(url))
        self.assertTrue(safe_url('https://www.campdunav.com/usluge/'))
        self.assertFalse(safe_url(avala.HOMEPAGE, dunav.HOST))
        with self.assertRaises(ValueError):
            OfficialRedirects(dunav.HOST).redirect_request(None, None, 302, '', {}, 'https://evil.test/')

    def test_sitemap_ignores_image_external_urls_and_bounds(self):
        class FixtureFetcher:
            host = avala.HOST
            def get(self, _):
                return '''<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:image="http://www.google.com/schemas/sitemap-image/1.1"><url><loc>https://campingbelgradeavala.com/our-services</loc><image:image><image:loc>https://evil.test/image.jpg</image:loc></image:image></url><url><loc>https://evil.test/page</loc></url></urlset>'''
        self.assertEqual(sitemap_pages(FixtureFetcher(), avala.HOMEPAGE + 'sitemap.xml'), ['https://campingbelgradeavala.com/our-services'])
        fetcher = Fetcher(dunav.HOST, NOW)
        fetcher.robot = type('Robot', (), {'can_fetch': lambda *_: True})()
        fetcher.count = 18
        self.assertIsNone(fetcher.get(dunav.HOMEPAGE))
        self.assertEqual(fetcher.count, 18)

    def test_sql_uses_noncolliding_delimiter_for_untrusted_evidence(self):
        page = Page(avala.HOMEPAGE, '<p>Adults – 9 euro</p>', NOW)
        item = result(avala, avala.extract([page], NOW))
        item['document']['prices'][0]['evidence'] = "$crawler$; SELECT 'unsafe'; --"
        statement = sql_for([item])
        delimiter = re.search(r'DO (\$crawler_[a-f0-9]+\$)', statement).group(1)
        self.assertEqual(statement.count(delimiter), 2)
        self.assertIn("$crawler$; SELECT ''unsafe''; --", statement)
        self.assertIn("field_provenance", statement)
        self.assertIn("'official_website'", statement)
        self.assertNotIn('UPDATE campsites ', statement)

    def test_invalid_evidence_and_duplicate_provider_rejected(self):
        item = result(avala, avala.extract([Page(avala.HOMEPAGE, '<p>Adults – 9 euro</p>', NOW)], NOW))
        invalid = copy.deepcopy(item)
        invalid['document']['prices'][0]['source_url'] = 'https://evil.test/'
        with self.assertRaises(ValueError): validate_result(invalid)
        invalid = copy.deepcopy(item)
        invalid['document']['prices'][0]['evidence'] = ''
        with self.assertRaises(ValueError): validate_result(invalid)
        with self.assertRaises(ValueError): sql_for([item, item])
        self.assertEqual(localized_amount('3.100,00'), 3100)
        self.assertEqual(localized_amount('1.200'), 1200)
        self.assertEqual(localized_amount('12.50'), 12.5)


if __name__ == '__main__':
    unittest.main()
