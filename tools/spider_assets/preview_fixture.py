#!/usr/bin/env python3
"""Visual smoke test with actual I6 profile dimensions, NOT Rust IK output."""
import json, math, argparse
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw, ImageFont
from compile import ROOT, SEGMENTS

# Dimensions in mm transcribed from stage24-skills 96394e0 morphology/rig RON.
# The synthetic projected joint positions below are only an asset fixture.
RATIOS=np.array([.105,.065,.255,.135,.19,.145,.105])
PROFILES={
 'trochosa_ruricola': (11.6,(5.6,4.1),(6,3.4),[.15,.13,.19,.15,.13,.1,.08],[[.9,.5,3.9,1.75,3.25,2.5,1.8],[.9,.5,3.4,1.575,2.925,2.5,1.8],[.9,.5,3.4,1.435,2.665,2.9,1.7],[.9,.5,4.4,1.96,3.64,4.8,2]]),
 'phidippus_regius': (11.7,(4.1,3.4),(7.6,4.6),[.13,.12,.18,.15,.13,.1,.08],[[1.1024,.6032,2.6936,1.7992,1.9032,1.3,.9984],[.8988,.4956,2.4024,1.302,1.4028,.9996,.8988],[.798,.5964,2.4024,1.1004,1.2012,1.302,.9996],[.798,.7035,2.898,.9975,2.1,1.9005,1.1025]]),
 'maratus_volans_male': (4.5,(1.8,1.55),(2.7,1.75),[.034,.032,.04,.034,.03,.0248,.02],[RATIOS*t for t in [3.7,3.45,4.9,4.35]]),
 'maratus_volans_female': (5,(1.95,1.65),(3.05,1.95),[.0374,.0352,.044,.0374,.033,.02728,.022],[RATIOS*t for t in [4.1,3.75,4.2,4.8]]),
 'misumena_vatia': (8.5,(3.5,3.2),(5,4.6),[.06375,.06,.075,.06375,.05625,.0465,.0375],[RATIOS*t for t in [11.3,10.4,6.9,7.5]])}

def affine(p,q,a,b,width):
    p,q,a,b=map(lambda v:np.array(v,dtype=float),(p,q,a,b));s=q-p;d=b-a
    sl=np.linalg.norm(s);dl=np.linalg.norm(d);u=s/sl;v=np.array([-u[1],u[0]]);normal=np.array([-d[1],d[0]])/dl*width
    m=np.outer(d/sl,u)+np.outer(normal,v);t=a-m@p
    assert np.max(np.abs(m@p+t-a))<1e-8 and np.max(np.abs(m@q+t-b))<1e-8
    return m,t


def fixture(name, pigment=False, extended=False, body_pixels=110):
    folder=ROOT/'assets/compiled'/name;meta=json.loads((folder/'sprites.json').read_text())['sprites']
    atlas=Image.open(folder/('yellow.png' if pigment else 'atlas.png')).convert('RGBA')
    length,pro,abd,radii,legs=PROFILES[name];scale=body_pixels/length
    # local +X forward maps to screen up; local +Y to screen right
    proj=lambda p:np.array([p[1],-p[0]])*scale
    draws=[]
    def add(key,m,t):
        x,y,w,h=meta[key]['rect']; draws.append((atlas.crop((x,y,x+w,y+h)),m,t))
    for side,sign in [('L',-1),('R',1)]:
        for i,parts in enumerate(legs):
            rx=[.75,.25,-.25,-.75][i];root=np.array([rx*pro[0]/2,sign*.98*pro[1]/2*math.sqrt(1-rx*rx)])
            angle=[43,75,105,140][i]
            if name=='misumena_vatia': angle=[38,72,108,146][i]
            # Deliberately constructed graphic pose, not biomechanics output.
            for j,(seg,L) in enumerate(zip(SEGMENTS,parts)):
                theta=math.radians(sign*(angle+[0,-12,-20,0,24,32,35][j])); next_=root+np.array([math.cos(theta),math.sin(theta)])*L*[.9,.9,.88,.83,.63,.86,.94][j]
                k=f'{side}{i+1}.{seg}';s=meta[k];m,t=affine(s['proximal'],s['distal'],proj(root),proj(next_),2*radii[j]*scale*1.8*(1.3 if name=='misumena_vatia' and i<2 else 1)/s['reference_width']);add(k,m,t);root=next_
    for k,center,dims in [('abdomen',[-pro[0]/2-abd[0]/2+length*.02,0],abd),('prosoma',[0,0],pro)]:
        s=meta[k];m=np.diag([dims[1]*scale/s['core'][2],dims[0]*scale/s['core'][3]]);add(k,m,proj(center)-m@np.array(s['proximal']))
    for side,sign in [('L',-1),('R',1)]:
        k=f'palp.{side}.{"extended" if extended else "retracted"}';s=meta[k];root=np.array([pro[0]*.41,sign*pro[1]*.18]);L=pro[0]/2*(.85 if extended else .55);end=root+np.array([L,sign*.1*L]);m,t=affine(s['proximal'],s['distal'],proj(root),proj(end),L*scale/np.linalg.norm(np.array(s['distal'])-s['proximal']));add(k,m,t)
    bounds=np.concatenate([np.array([m@np.array(p)+t for p in [(0,0),(im.width,0),(0,im.height),im.size]]) for im,m,t in draws]);lo=np.floor(bounds.min(axis=0)).astype(int)-2;hi=np.ceil(bounds.max(axis=0)).astype(int)+2;size=tuple(hi-lo);out=Image.new('RGBA',size)
    for im,m,t in draws:
        inv=np.linalg.inv(m);offset=inv@(lo-t);layer=im.transform(size,Image.Transform.AFFINE,(inv[0,0],inv[0,1],offset[0],inv[1,0],inv[1,1],offset[1]),Image.Resampling.BICUBIC);out.alpha_composite(layer)
    return out


def main():
    p=argparse.ArgumentParser();p.add_argument('out',type=Path);args=p.parse_args();args.out.mkdir(parents=True,exist_ok=True)
    cases=[('trochosa_ruricola',False,'Aranha-lobo'),('phidippus_regius',False,'Papa-mosca real'),('maratus_volans_male',False,'Pavão macho'),('maratus_volans_female',False,'Pavão fêmea'),('misumena_vatia',False,'Caranguejo branca'),('misumena_vatia',True,'Caranguejo amarela')]
    sheet=Image.new('RGB',(1200,1050),'#edf0ed');d=ImageDraw.Draw(sheet);font=ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf',19) if Path('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf').exists() else ImageFont.load_default();d.text((25,15),'AranhaPet | prévia de texturas em poses sintéticas (não são saídas do IK)',font=font,fill='#26342d')
    for i,(name,pigment,label) in enumerate(cases):
        im=fixture(name,pigment,body_pixels=105);key=name+('_yellow' if pigment else '');im.save(args.out/(key+'.png'));ext=fixture(name,pigment,extended=True,body_pixels=105);ext.save(args.out/(key+'_extended.png'))
        x=i%3*400;y=i//3*500+50;d.rounded_rectangle((x+8,y+5,x+392,y+490),radius=10,fill='#fff');d.text((x+25,y+20),label,font=font,fill='#26342d');im.thumbnail((370,390),Image.Resampling.LANCZOS);sheet.paste(im,(x+200-im.width//2,y+230-im.height//2),im);small=fixture(name,pigment,body_pixels=26);sheet.paste(small,(x+200-small.width//2,y+445-small.height//2),small)
    sheet.save(args.out/'contact.png')

if __name__=='__main__':main()
