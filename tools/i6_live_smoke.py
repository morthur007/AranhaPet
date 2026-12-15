#!/usr/bin/env python3
import json,subprocess,sys
from pathlib import Path

def main():
    binary=Path(sys.argv[1]).resolve();output=Path(sys.argv[2]).resolve();output.mkdir(parents=True,exist_ok=True)
    with (output/'stderr.log').open('w') as err:
        with subprocess.Popen([str(binary),str(output),'1','--community','--live'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=err,text=True,bufsize=1) as p:
            def read():
                line=p.stdout.readline()
                if not line or line.startswith('ERR'):raise RuntimeError(line or 'engine ended')
                return json.loads(line)
            def cmd(s):
                p.stdin.write(s+'\n');p.stdin.flush();return read()
            f=read();assert f['bounds']==[250,175];assert len({a['species'] for a in f['animals']})==4
            saved=cmd('step 17');assert cmd('save')==saved;cmd('step 31');assert cmd('load')==saved
            assert cmd('quit')==saved
            assert p.wait(timeout=10)==0
    print('I6 four-species live protocol and exact load PASS')
if __name__=='__main__':main()
