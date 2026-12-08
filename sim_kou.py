import sys
U={
 '步兵':(100,5,3,1,10,0.3,1.0,0.5,0.2),'摩托化步兵':(140,8,6,1,16,0.3,1.1,0.5,0.2),
 '装甲车':(280,20,8,3,30,2.5,0.6,0.4,0.4),'轻型坦克':(450,38,7,2,55,0.2,1.3,0.5,0.6),
 '突击火箭炮':(160,8,5,8,60,0.1,0.7,0.3,1.5),'重型坦克':(900,65,4,2,80,0.1,1.2,0.4,0.8),
 '重型火箭炮':(180,6,3,10,100,0.1,0.5,0.3,2.0),
 '歼击机':(380,32,10,4,58,2.5,0.6,0.3,0.3),'轰炸机':(800,60,6,6,100,0.2,1.5,1.0,1.5),
 '特战队':(700,55,11,5,95,1.0,1.5,0.8,1.0),
}
C={
 '碉堡':(300,15,0,3,20,0.3,1.5,0.5),'反坦克炮':(250,20,0,6,60,0.1,2.5,0.4),
 '防空炮':(200,12,0,6,45,2.5,0.3,0.5),'榴弹炮阵地':(400,25,0,10,70,0.1,1.8,0.3),
 '岸防导弹':(350,18,0,12,80,0.3,0.4,2.5),
}
def sys_of(t):
    if t in ('步兵','摩托化步兵','卡车','装甲车','轻型坦克','突击火箭炮','重型坦克','重型火箭炮'):return '地'
    if t in ('侦察机','歼击机','轰炸机','特战队'):return '空'
    if t in ('驱逐舰','护卫舰','潜艇','战列舰','航空母舰'):return '海'
    return '城防'
INST={
 1:( {'步兵':2152,'摩托化步兵':304}, {'碉堡':264}, (16,18,51)),
 2:( {'装甲车':1899,'摩托化步兵':1931,'步兵':667}, {'碉堡':3662}, (36,16,12)),
 3:( {'装甲车':6034,'轻型坦克':381,'歼击机':3}, {'碉堡':3190}, (20,48,15)),
 4:( {'轻型坦克':6384,'装甲车':2974,'歼击机':199}, {'反坦克炮':233,'防空炮':670,'碉堡':1}, (13,13,47)),
 5:( {'轰炸机':13233,'突击火箭炮':1396,'歼击机':161,'重型坦克':12}, {'反坦克炮':1443,'防空炮':415,'碉堡':3382}, (18,11,7)),
 6:( {'歼击机':12253,'重型坦克':1478,'突击火箭炮':596,'轰炸机':24}, {'碉堡':2708,'防空炮':191,'反坦克炮':146}, (14,16,33)),
 7:( {'轰炸机':4578,'歼击机':8817,'特战队':3995,'重型坦克':3,'重型火箭炮':10}, {'碉堡':6848,'反坦克炮':784,'防空炮':1242}, (20,38,20)),
 8:( {'重型坦克':14274,'特战队':1193,'重型火箭炮':134,'歼击机':376}, {'防空炮':735,'榴弹炮阵地':1379,'反坦克炮':77}, (22,11,7)),
 9:( {'特战队':17623,'重型火箭炮':1436,'歼击机':9530,'重型坦克':27}, {'榴弹炮阵地':8784,'反坦克炮':583,'防空炮':0}, (13,33,15)),
 10:( {'重型坦克':50727,'歼击机':8413,'特战队':4165,'重型火箭炮':746}, {'榴弹炮阵地':626,'防空炮':85,'反坦克炮':367}, (14,42,20)),
}
RATIO={'重型坦克':0.4,'重型火箭炮':0.3,'歼击机':0.3}
ADMG=1.144; AARM=1.144

def simulate(L, N, ratio=RATIO, detail=False):
    atk=[]
    for t,r in ratio.items():
        n=int(round(N*r))
        if n<=0:continue
        hp,ar,sp,rg,dm,*_=U[t]
        atk.append({'side':1,'type':t,'hp':hp,'armor':ar*AARM,'dmg':dm*ADMG,'speed':sp,'range':rg,
                    'vs':(U[t][5],U[t][6],U[t][7],U[t][8]),'count':n,'pos':0,'sys':sys_of(t)})
    mil,defn,off=INST[L]
    mo_dmg=1+off[0]*0.004; mo_arm=1+off[1]*0.004; mo_spd=1+off[2]*0.003
    de=[]
    for t,n in mil.items():
        if n<=0:continue
        hp,ar,sp,rg,dm,*_=U[t]
        de.append({'side':0,'type':t,'hp':hp,'armor':ar*mo_arm,'dmg':dm*mo_dmg,'speed':sp*mo_spd,
                   'range':rg,'vs':(U[t][5],U[t][6],U[t][7],U[t][8]),'count':n,'pos':0,'sys':sys_of(t)})
    for t,n in defn.items():
        if n<=0:continue
        hp,ar,sp,rg,dm,*_=C[t]
        de.append({'side':0,'type':t,'hp':hp,'armor':ar,'dmg':dm,'speed':0,'range':rg,
                   'vs':(C[t][4],C[t][5],C[t][6]),'count':n,'pos':0,'sys':'城防'})
    wall={'side':0,'type':'城墙','hp':5000*L*L,'armor':100*L*L,'dmg':0,'speed':0,'range':0,
          'vs':None,'count':1,'pos':0,'sys':'城防'}
    de.append(wall)
    maxr=0
    for u in atk+de:
        if u['type']=='城墙':continue
        if u['speed']>0 or u['sys']=='城防': maxr=max(maxr,u['range'])
    af=max([u['speed'] for u in atk]+[0]); df=max([u['speed'] for u in de if u['speed']>0]+[0])
    Llen=maxr+af+df+1
    for u in atk: u['pos']=Llen
    for turn in range(1,31):
        atk_front=max([u['pos'] for u in atk if u['count']>0]+[0])
        de_front=min([u['pos'] for u in de if u['count']>0 and u['type']!='城墙']+[0])
        actors=sorted([u for u in atk+de if u['count']>0 and u['type']!='城墙'],
                      key=lambda u:(-u['speed'], u['side']==0))
        for u in actors:
            if u['count']<=0:continue
            if u['speed']>0:
                if u['side']==1:
                    new=u['pos']-u['speed']
                    if new<de_front: new=de_front
                    if new<0: new=0
                    u['pos']=new
                else:
                    new=u['pos']+u['speed']
                    if new>atk_front: new=atk_front
                    if new>Llen: new=Llen
                    u['pos']=new
            if u['side']==1:
                guards=[e for e in de if e['count']>0 and e['sys']!='城防' and e['type']!='城墙']
                cities=[e for e in de if e['count']>0 and e['sys']=='城防']
                cand=guards if guards else (cities if cities else [wall])
            else:
                cand=[e for e in atk if e['count']>0]
            inr=[e for e in cand if abs(u['pos']-e['pos'])<=u['range']]
            if not inr: continue
            tgt=min(inr,key=lambda e:abs(u['pos']-e['pos']))
            d=abs(u['pos']-tgt['pos'])
            coeff=1.0
            if u['range']>0: coeff=1.2-(d/u['range'])*0.4
            tsys=tgt['sys']; vv=u['vs']
            if tsys=='地':vc=vv[1]
            elif tsys=='空':vc=vv[0]
            elif tsys=='海':vc=vv[2]
            else:vc=vv[3]
            total=u['count']*u['dmg']*coeff*vc
            tarm=tgt['armor']*(1 if tgt['type']=='城墙' else tgt['count'])
            real=max(0,total-tarm)
            tgt['count']-=real//tgt['hp']
    guard_left=any(e['count']>0 for e in de if e['sys']!='城防' and e['type']!='城墙')
    city_left=any(e['count']>0 for e in de if e['sys']=='城防')
    wall_alive=wall['count']>0
    atk_alive=any(u['count']>0 for u in atk)
    if detail:
        print(f"--- L{L} N={N} ---")
        print("守军剩余:",{e['type']:e['count'] for e in de if e['sys']!='城防' and e['type']!='城墙' and e['count']>0})
        print("城防剩余:",{e['type']:e['count'] for e in de if e['sys']=='城防' and e['count']>0})
        print("墙alive:",wall_alive,"攻方剩余:",sum(u['count'] for u in atk))
    return (not guard_left) and (not city_left) and (not wall_alive) and atk_alive

def minN(L, ratio=RATIO):
    lo,hi=1,2000000; best=None
    while lo<hi:
        mid=(lo+hi)//2
        if simulate(L,mid,ratio): hi=mid; best=mid
        else: lo=mid+1
    if best is None:
        return 2000000 if simulate(L,2000000,ratio) else None
    return best

if __name__=='__main__':
    if len(sys.argv)>1 and sys.argv[1]=='debug':
        for L in (5,9): simulate(L,300000,detail=True)
        sys.exit()
    ratios={'均衡(坦0.4/火0.3/歼0.3)':RATIO,'对空强化(坦0.3/火0.2/歼0.5)':{'重型坦克':0.3,'重型火箭炮':0.2,'歼击机':0.5}}
    for rn,r in ratios.items():
        print(f"### 阵容: {rn}")
        for L in range(1,11):
            m=minN(L,r)
            if m is None: print(f"  L{L}: 200万仍未胜")
            else: print(f"  L{L}: 最小总兵力≈{m}")
