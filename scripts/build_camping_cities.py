#!/usr/bin/env python3
"""Build the offline city/municipal-seat list from a downloaded GeoNames RS.zip."""
import argparse
import json
from pathlib import Path
import unicodedata
import zipfile

# Preserve public API identifiers and Serbian display names of the original list.
LEGACY = {'beograd': 'Beograd', 'novi-sad': 'Novi Sad', 'nis': 'Niš', 'kragujevac': 'Kragujevac', 'subotica': 'Subotica', 'zrenjanin': 'Zrenjanin', 'sombor': 'Sombor', 'sremska-mitrovica': 'Sremska Mitrovica', 'pancevo': 'Pančevo', 'vrsac': 'Vršac', 'sabac': 'Šabac', 'valjevo': 'Valjevo', 'loznica': 'Loznica', 'uzice': 'Užice', 'cacak': 'Čačak', 'kraljevo': 'Kraljevo', 'novi-pazar': 'Novi Pazar', 'krusevac': 'Kruševac', 'jagodina': 'Jagodina', 'pozarevac': 'Požarevac', 'smederevo': 'Smederevo', 'bor': 'Bor', 'zajecar': 'Zaječar', 'pirot': 'Pirot', 'leskovac': 'Leskovac', 'vranje': 'Vranje', 'prijepolje': 'Prijepolje'}

def normalize(name):
    return ''.join(c for c in unicodedata.normalize('NFKD', name.casefold().replace('đ','dj')) if not unicodedata.combining(c))

def build(archive):
    with zipfile.ZipFile(archive) as source:
        rows=[line.split('\t') for line in source.read('RS.txt').decode().splitlines()]
    rows=[r for r in rows if r[6]=='P' and (r[7] in ('PPLC','PPLA','PPLA2','PPLA3','PPLA4') or r[0] in ('789210','3190947'))]
    # A second central-square POI duplicates the actual Pirot city center.
    rows=[r for r in rows if r[0]!='12750082']
    matched={}
    for identifier, name in LEGACY.items():
        candidates=[r for r in rows if normalize(name) in {normalize(n) for n in [r[1],r[2],*r[3].split(',')]}]
        if not candidates:
            raise ValueError(f'Legacy city missing from source: {name}')
        best=min(candidates,key=lambda r:(normalize(r[1])!=normalize(name),r[7]!='PPLC',int(r[0])))
        matched[best[0]]=(identifier,name)
    result=[]
    for r in rows:
        identifier,name=matched.get(r[0],('geonames-'+r[0],r[1]))
        if r[0]=='6619277': name='Knjaževac'
        result.append(dict(id=identifier,name=name,latitude=float(r[4]),longitude=float(r[5]),geonames_id=r[0],feature_code=r[7]))
    if len({c['id'] for c in result})!=len(result): raise ValueError('Duplicate city identity')
    return sorted(result,key=lambda c:normalize(c['name']))

if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive',type=Path)
    parser.add_argument('--output',type=Path,default=Path(__file__).resolve().parents[1]/'backend/data/serbian-cities.json')
    args=parser.parse_args()
    data=build(args.archive)
    args.output.write_text(json.dumps(data,ensure_ascii=False,indent=2)+'\n')
    print(f'Wrote {len(data)} city and municipal-seat records')
