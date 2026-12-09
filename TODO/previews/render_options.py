"""Draw standalone UI proposals, without launching a browser or calling APIs.

These images illustrate the accompanying HTML proposal, not a running application.
Run: python3 TODO/previews/render_options.py
"""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

OUT = Path(__file__).parent
FONT = Path('/usr/share/fonts/truetype/dejavu')
if not (FONT / 'DejaVuSans.ttf').exists():
    FONT = Path('/usr/share/fonts/truetype/liberation')
REG = FONT / ('DejaVuSans.ttf' if 'dejavu' in str(FONT) else 'LiberationSans-Regular.ttf')
BOLD = FONT / ('DejaVuSans-Bold.ttf' if 'dejavu' in str(FONT) else 'LiberationSans-Bold.ttf')
INK, MUTED, GREEN = '#243f32', '#738174', '#2e7151'

def font(size=16, bold=False):
    return ImageFont.truetype(str(BOLD if bold else REG), size)

def text(x, y, value, size=16, color=INK, bold=False):
    draw.text((x, y), value, fill=color, font=font(size, bold))

def box(x, y, w, h, fill='white', outline='#dce5da', radius=12):
    draw.rounded_rectangle((x, y, x+w, y+h), radius=radius, fill=fill, outline=outline, width=1)

def icon(x, y, kind='rain', scale=1):
    def p(a,b): return (round(x+a*scale), round(y+b*scale))
    def ellipse(bounds, fill): draw.ellipse((*p(*bounds[:2]), *p(*bounds[2:])), fill=fill)
    if kind == 'unknown':
        draw.ellipse((*p(6,3),*p(39,36)), outline='#adb5a5',width=max(1,round(2*scale)))
        draw.line((p(23,9),p(23,20),p(30,23)), fill='#adb5a5',width=max(1,round(2*scale)))
        return
    if kind == 'sun': ellipse((20,0,44,24), '#e6be5d')
    for bounds in [(3,16,27,35),(13,6,37,34),(28,15,48,35)]: ellipse(bounds, '#a9bdc8')
    draw.rounded_rectangle((*p(10,23),*p(42,35)), radius=max(1,round(4*scale)),fill='#a9bdc8')
    if kind in ('rain','storm'):
        for a in [12,25,38]: draw.line((p(a,39),p(a-3,46)),fill='#6b9fc2',width=max(1,round(2*scale)))
    if kind == 'storm':
        draw.polygon([p(27,26),p(18,41),p(25,39),p(22,53),p(36,34),p(29,35)],fill='#d6a34d')
    if kind == 'snow':
        for a in [13,33]:
            draw.line((p(a-4,43),p(a+4,43)),fill='#8a9ec6',width=max(1,round(2*scale)))
            draw.line((p(a,39),p(a,47)),fill='#8a9ec6',width=max(1,round(2*scale)))
            draw.line((p(a-3,40),p(a+3,46)),fill='#8a9ec6',width=max(1,round(2*scale)))
            draw.line((p(a+3,40),p(a-3,46)),fill='#8a9ec6',width=max(1,round(2*scale)))

def badge(x,y,label,kind):
    w = int(draw.textlength(label,font=font(14)))+48
    box(x,y,w,33,fill='#edf3f7' if kind=='rain' else '#f4efdf' if kind=='storm' else '#edf0f8',outline=None,radius=8)
    icon(x+6,y+3,kind,.48);text(x+34,y+8,label,14)
    return w

def base(mode):
    global image, draw
    image=Image.new('RGB',(1360,1000),'#eaf0e9');draw=ImageDraw.Draw(image)
    box(0,0,1360,70,fill='white',outline=None,radius=0)
    text(50,23,'WeatherApp  /  Kampovanje',22,bold=True)
    text(910,27,'VIZUELNI PREDLOG · IZMIŠLJENI PODACI',13,'#7b755d')
    text(55,112,'Rezultati: Beograd · 50 km',25,bold=True)
    box(1030,103,275,48,GREEN,None);text(1056,118,'Vremenska prognoza',17,'white',True)
    for i,name in enumerate(['Kamp Dunav','Camping Belgrade Avala','Primer planinskog kampa']):
        x=55+i*420;box(x,200,395,690,'#fafcf8');text(x+22,228,name,20,bold=True)
    tint=Image.new('RGBA',image.size,(22,47,37,105));image=Image.alpha_composite(image.convert('RGBA'),tint).convert('RGB');draw=ImageDraw.Draw(image)
    box(107,55,1146,862,'#fffefa','#dce4d7',22)
    box(108,56,1144,118,'#f5f8f0',None,22)
    draw.rectangle((108,135,1252,174),fill='#f5f8f0')
    labels=['DNEVNE KARTICE I DETALJI','KALENDAR BORAVKA','INTERAKTIVNA VREMENSKA LINIJA']
    text(139,80,f'PREDLOG {mode} · {labels[mode-1]}',12,GREEN,True)
    text(139,104,'Vreme tokom vašeg boravka',29,bold=True)
    text(140,145,'09–19. decembar 2026. · 10 dana boravka',14,MUTED)
    box(1180,81,43,43,'white','#d0dbce',22)
    draw.line((1195,96,1208,109),fill=INK,width=2);draw.line((1208,96,1195,109),fill=INK,width=2)
    text(140,193,'Prognoza za izabrani kamp',12,MUTED)
    box(140,216,568,44,'white','#d9e3d6',9);text(154,228,'Kamp Dunav',16,bold=True);text(679,226,'⌄',18)
    text(900,211,'Demonstracija · OpenWeather format',12,MUTED)
    text(900,236,'Primer preuzimanja: 09.12. u 13:00',12,MUTED)
    box(140,277,1080,68,'#eef4e9','#dce6d5',11)
    icon(153,291,'unknown',.8)
    text(201,290,'Prognoza za narednih 5 dana od upita',15,bold=True)
    text(201,316,'9. i 14. decembar delimično · za 15–18. decembar prognoza još nije dostupna.',13,MUTED)
    draw.line((140,868,1220,868),fill='#e6e9df')
    text(140,881,'Ilustracija rasporeda · nije snimak aplikacije niti stvarna prognoza.',12,MUTED)
    text(140,947,'Oznake na kartici kampa:',15,'white',True)
    a=badge(380,939,'Kiša','rain');b=badge(390+a,939,'Grmljavina','storm');badge(400+a+b,939,'Sneg','snow')
    text(890,949,'Samo za dostupni deo boravka',13,'#edf2e9')

DATES=['SRE 09.12.','ČET 10.12.','PET 11.12.','SUB 12.12.','NED 13.12.','PON 14.12.','UTO 15.12.','SRE 16.12.','ČET 17.12.','PET 18.12.']
KINDS=['rain','storm','sun','rain','snow','cloud']+['unknown']*4
TEMPS=['7° / 3°','8° / 4°','9° / 3°','6° / 2°','3° / 0°','4° / 1°']+['—']*4

def day(x,y,i,w=101,h=113):
    unknown=i>5;active=i==1
    fill='#f1f3ed' if unknown else '#eef5e9' if active else 'white'
    box(x,y,w,h,fill,GREEN if active else '#e0e6d9',10)
    text(x+9,y+12,DATES[i],11,'#8c9586' if unknown else INK,True)
    icon(x+w/2-20,y+31,KINDS[i],.8)
    text(x+max(8,w/2-26),y+77,TEMPS[i],13,'#8d9686' if unknown else INK,True)
    if h>109:text(x+9,y+h-20,'Bez podataka' if unknown else 'Delimično' if i in (0,5) else 'Prognoza',10,MUTED)

def metric(x,y,w,label,value):
    box(x,y,w,69,'#f5f7f0','#e9ede2',9);text(x+14,y+12,label,11,MUTED);text(x+14,y+36,value,18,bold=True)

def slots(x,y,totalwidth,n=5):
    w=(totalwidth-(n-1)*10)/n
    for i in range(n):
        left=x+i*(w+10);box(left,y,w,111,'white','#e3e9dc',9)
        text(left+15,y+12,['07:00','10:00','13:00','16:00','19:00'][i],12,MUTED)
        icon(left+15,y+32,'storm' if i==2 else 'rain',.65)
        text(left+w-64,y+39,f'{4+i} °C',18,bold=True)
        text(left+15,y+87,'2,4 mm / 3 h' if i==2 else '0,8 mm / 3 h',11,'#5d8ca8')

def first():
    text(140,364,'Izaberite dan za pregled prognoze po terminima.',13,MUTED)
    for i in range(10):day(140+i*109,391,i,w=99,h=116)
    box(140,527,1080,320,'white','#e0e7d9',14)
    text(163,549,'ČETVRTAK, 10. DECEMBAR · KAMP DUNAV',11,GREEN,True)
    text(163,573,'Kiša i moguća grmljavina',22,bold=True)
    text(163,606,'Sažetak dostupnih termina. Kliknite na drugi dan za detalje.',12,MUTED)
    icon(969,552,'storm',1.15);text(1039,563,'4° do 8°',28,bold=True)
    for i,(label,value) in enumerate([('Padavine u dostupnim terminima','6,2 mm kiše'),('Verovatnoća padavina','80%'),('Vetar','4 m/s')]):metric(163+i*352,640,337,label,value)
    slots(163,725,1034)

def second():
    text(140,368,'Decembar 2026. · vaš boravak',16,bold=True)
    for i in range(10):day(140+(i%5)*111,402+(i//5)*151,i,w=101,h=137)
    text(140,716,'● Dostupna prognoza     ◷ Delimično     ○ Bez podataka',12,MUTED)
    box(731,365,489,481,'white','#e0e7d9',14)
    text(755,389,'IZABRAN DAN · ČETVRTAK, 10.12.',11,GREEN,True)
    text(755,419,'Kiša i grmljavina',23,bold=True)
    text(755,454,'Kamp Dunav · prikaz u vremenu Srbije',12,MUTED)
    icon(758,494,'storm',1.5);text(862,505,'4° do 8°',35,bold=True)
    metric(755,579,213,'Ukupna kiša u terminima','6,2 mm')
    metric(981,579,213,'Vetar','4 m/s')
    text(755,669,'Termini od tri sata',13,bold=True)
    slots(755,697,439,3)
    text(140,775,'Klik na sivi dan otvara poruku:',13,MUTED)
    text(140,798,'„Prognoza još nije dostupna za ovaj datum.”',13,bold=True)

def third():
    box(140,365,1080,303,'white','#e0e7d9',14)
    text(162,387,'Temperatura u dostupnom periodu',19,bold=True)
    text(162,417,'Kliknite na tačku za detalje izabranog datuma.',12,MUTED)
    box(918,382,137,32,'#edf5e9','#c4d9bd',8);text(934,392,'Temperatura',12,GREEN,True)
    box(1065,382,128,32,'white','#dce4d7',8);text(1084,392,'Padavine',12,MUTED)
    for y,label in [(459,'10°'),(511,'5°'),(563,'0°')]:
        draw.line((201,y,1185,y),fill='#e5ebdf');text(163,y-7,label,12,MUTED)
    points=[(204,520),(270,492),(338,502),(405,480),(473,489),(541,468),(609,484),(677,508),(745,530),(813,556),(881,561),(949,540),(1017,546),(1085,524),(1184,517)]
    draw.polygon(points+[(1184,582),(204,582)],fill='#edf5e9')
    draw.line(points,fill='#51835f',width=3)
    for j,i in enumerate([0,3,5,8,11,14]):
        x,y=points[i];draw.ellipse((x-5,y-5,x+5,y+5),fill=GREEN if j==1 else 'white',outline=GREEN,width=2)
        text(x-20,592,f'{9+j}. dec.',12,MUTED)
    box(162,620,1036,32,'#f1f6eb',None,8);text(177,630,'10.12. · Kiša i grmljavina',12,bold=True);text(807,630,'Grafikon ne prikazuje nepoznate dane.',12,MUTED)
    text(140,690,'Ceo boravak · izaberite dan',14,bold=True);text(890,691,'Sivo: prognoza još nije dostupna',12,MUTED)
    for i in range(10):day(140+i*109,720,i,w=99,h=121)

def main():
    for mode,render in enumerate([first,second,third],1):
        base(mode);render();image.save(OUT/f'weather-option-{mode}.png')
    print('Created three standalone UI illustrations in TODO/previews/.')

if __name__=='__main__':main()
