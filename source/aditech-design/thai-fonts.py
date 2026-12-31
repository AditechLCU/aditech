import glob,shutil,hashlib,os
from fontTools.ttLib import TTFont
R='/home/claude/oss/craft-fonts-design/'
ofl=open(R+'fonts/sarabun/OFL.txt').read(); body=ofl[ofl.index('This Font Software is licensed'):]
want={'chonburi':[('400Regular','Regular')],'charm':[('400Regular','Regular'),('700Bold','Bold')],
'trirong':[('400Regular','Regular'),('700Bold','Bold'),('400Regular_Italic','Italic'),('700Bold_Italic','Bold Italic')],
'mitr':[('400Regular','Regular'),('300Light','Light'),('600SemiBold','Semibold')],'pridi':[('400Regular','Regular'),('300Light','Light'),('600SemiBold','Semibold')]}
out=[]
for k,l in want.items():
    F=k.capitalize(); d=R+f'fonts/{k}/'; os.makedirs(d,exist_ok=True)
    for src,st in l:
        a=f'/tmp/gf/x/expo-google-fonts-{k}-0.4.1/package/{src}/{F}_{src}.ttf'; n=f'{F}-{st.replace(" ","")}.ttf'
        shutil.copy(a,d+n); t=TTFont(d+n); g=lambda i:(t['name'].getDebugName(i) or '')
        print(k,st,'|',g(1),'|',g(2),'|',g(16),g(17),'|',g(0)[:90],'|',g(13)[:60])
        out.append(f"{F} | {st} | fonts/{k}/{n} | Thai,Latn | OFL-1.1 | fonts/{k}/OFL.txt | {hashlib.sha256(open(d+n,'rb').read()).hexdigest()} | https://github.com/google/fonts/tree/main/ofl/{k}")
        c=g(0)
    open(d+'OFL.txt','w').write(c+'\n\n'+body)
m=R+'fonts/manifest.txt'; s=open(m).read().rstrip('\n'); s=s.split('\nChonburi |')[0]
open(m,'w').write(s+'\n'+'\n'.join(out)+'\n')
