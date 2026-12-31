"""A pretend LAN on a TAP device, to test the scanner against Wi-Fi devices that sleep.
usage: unshare -n python3 fake_lan.py <command...>
.1 router (ARP+ping)  .20 wired PC  .30 phone: ARP only, wakes after 4 s   .31 phone: hears 1 ARP in 5
.32 phone: wakes after 11 s   .33 wakes after 30 s  .50 answers ARP after 2.5 s   PROXY=1: router answers for every address"""
import fcntl,os,socket,struct,subprocess,sys,threading,time
f=os.open('/dev/net/tun',os.O_RDWR); fcntl.ioctl(f,0x400454ca,struct.pack('16sH',b'tap0',0x1002))
s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM)
def addr(ip): return struct.pack('16sH2s4s8s',b'tap0',socket.AF_INET,b'\0\0',socket.inet_aton(ip),b'')
fcntl.ioctl(s,0x8916,addr('192.168.77.5')); fcntl.ioctl(s,0x891c,addr('255.255.255.0')); fcntl.ioctl(s,0x8914,struct.pack('16sH',b'tap0',0x43))
T0=time.time(); heard={}
def mac(n): return bytes([2,0x11,0x22,0x33,0x44,n])
def csum(b):
    t=sum(struct.unpack('!%dH'%(len(b)//2),b+(b'' if len(b)%2==0 else b'\0'))) if len(b)%2==0 else 0
    t=(t>>16)+(t&0xffff); t+=t>>16; return ~t&0xffff
def answers(n):
    t=time.time()-T0
    if n in(1,20): return 0.002
    if n==30 and t>4: return .1
    if n==32 and t>11: return .1
    if n==33 and t>30: return .1
    if n==50: return 2.5
    if n==31:
        heard[n]=heard.get(n,0)+1
        if heard[n]%5==0: return .2
    if os.environ.get('PROXY') and n!=5: return .002
def lan():
    while True:
        p=os.read(f,2000); et=p[12:14]
        if et==b'\x08\x06' and p[20:22]==b'\0\1':
            n=p[41]; d=answers(n)
            if d is None: continue
            m=mac(n if n in(1,20,30,31,32,33,50) else 1)
            r=p[6:12]+m+b'\x08\x06'+p[14:20]+b'\0\2'+m+p[38:42]+p[22:28]+p[28:32]
            threading.Timer(d,os.write,(f,r)).start()
        elif et==b'\x08\0' and p[23]==1 and p[34]==8 and p[33] in(1,20):
            ic=b'\0\0\0\0'+p[38:]; ic=b'\0\0'+struct.pack('!H',csum(ic))+ic[4:]
            os.write(f,p[6:12]+p[0:6]+p[12:26]+p[30:34]+p[26:30]+ic)
threading.Thread(target=lan,daemon=True).start()
sys.exit(subprocess.call(sys.argv[1:]))
