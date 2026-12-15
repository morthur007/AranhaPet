#!/usr/bin/env python3
"""Deterministic magenta-key compiler for AranhaPet's dorsal atlas convention."""
import argparse
import hashlib
import json
from pathlib import Path

import cv2
import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
SOURCES = {
    'trochosa_ruricola': 'atlas-lobo.jpeg',
    'phidippus_regius': 'atlas-papa-mosca-real.jpeg',
    'maratus_volans_female': 'atlas-pavao-femea.jpeg',
    'maratus_volans_male': 'atlas-pavao-macho.jpeg',
    'misumena_vatia': 'atlas-carangueijo.jpeg',
}
PALP_ORDER = list(SOURCES)  # explicit left-to-right order of the auxiliary atlas
SEGMENTS = ('coxa', 'trochanter', 'femur', 'patella', 'tibia', 'metatarsus', 'tarsus')
ROWS = [f'{side}{pair}' for pair in range(1, 5) for side in 'LR']
PAD = 22


def detect(path, expected):
    rgb = np.asarray(Image.open(path).convert('RGB')).astype(np.int16)
    delta = np.minimum(rgb[:, :, 0], rgb[:, :, 2]) - rgb[:, :, 1]
    core = (delta < 75) | (rgb[:, :, 2] < 110)
    _, labels, stats, centers = cv2.connectedComponentsWithStats(core.astype('uint8'), 8)
    ids = [i for i in range(1, len(stats)) if stats[i, 4] >= 500]
    if len(ids) != expected:
        raise ValueError(f'{path}: expected {expected} major components; found {len(ids)}')
    return rgb, delta, labels, stats, centers, ids


def classify(data):
    _, _, _, stats, centers, ids = data
    # The body column has four elements, separated from the 56 leg pieces.
    left = sorted(ids, key=lambda i: centers[i, 0])[:4]
    body = sorted(left, key=lambda i: centers[i, 1])
    palps = sorted(body[2:], key=lambda i: centers[i, 0])
    out = {'prosoma': body[0], 'abdomen': body[1],
           'palp.L.extended': palps[0], 'palp.R.extended': palps[1]}
    rest = sorted(set(ids) - set(left), key=lambda i: centers[i, 1])
    previous = -1
    for row, name in enumerate(ROWS):
        group = sorted(rest[row*7:row*7+7], key=lambda i: centers[i, 0])
        lo, hi = min(centers[i, 1] for i in group), max(centers[i, 1] for i in group)
        if lo <= previous or hi - lo > stats[group, 3].max():
            raise ValueError(f'ambiguous row {name}')
        previous = hi
        for seg, i in zip(SEGMENTS, group):
            out[f'{name}.{seg}'] = i
    return out


def crop(data, i, kind):
    rgb, delta, labels, stats, _, _ = data
    x,y,w,h,_ = map(int, stats[i]); H,W = labels.shape
    x0,y0,x1,y1=max(0,x-PAD),max(0,y-PAD),min(W,x+w+PAD),min(H,y+h+PAD)
    lab = labels[y0:y1,x0:x1]
    own = lab == i
    # Recover antialiased hairs close to the component, but not a neighbor.
    near = cv2.dilate(own.astype('uint8'), cv2.getStructuringElement(cv2.MORPH_ELLIPSE,(2*PAD+1,2*PAD+1))) > 0
    d = delta[y0:y1,x0:x1].astype(np.float32)
    a = np.clip((235-d)/160,0,1) * near
    a[(lab != 0) & ~own] = 0
    a[own] = 1
    # JPEG/WebP chroma spill can extend inside the thresholded silhouette.
    # Correct the border only; preserve true iridescent interior colors.
    edge = cv2.distanceTransform(own.astype('uint8'), cv2.DIST_L2, 5) < 10
    a[edge] = np.minimum(a[edge], np.clip((245-d[edge])/230,0,1))
    a[a < .045] = 0
    # Unmix the magenta background only on fringe pixels. Fully opaque
    # pixels (including the peacock's natural iridescence) stay unchanged.
    color = rgb[y0:y1,x0:x1].astype(np.float32)
    bg = np.array([255.,0.,255.],dtype=np.float32)
    alpha = a[:,:,None]
    color = np.clip((color-bg*(1-alpha))/np.maximum(alpha,.045),0,255)
    # Remove residual magenta in the transition zone after unmixing.
    fringe = edge & (d > 20) & (a > 0)
    spill = np.maximum(0, np.minimum(color[:,:,0],color[:,:,2])-color[:,:,1])
    red_dominant = color[:,:,0] >= color[:,:,2]
    color[:,:,2] -= spill * fringe * red_dominant
    color[:,:,0] -= spill * fringe * ~red_dominant
    color[a==0] = 0
    im = Image.fromarray(np.dstack((color,np.rint(a*255))).astype('uint8'))
    bx,by=x-x0,y-y0
    # Pivots are in source-local pixel coordinates, not packed-atlas space.
    if kind.startswith('palp.'):
        yy,xx=np.nonzero(own & (np.indices(own.shape)[0] <= by+max(3,h*.14)))
        proximal=[float(np.median(xx)),by+h*.07]
        distal=[bx+w*.5,by+h*.93]
        reference_width=float(w)
    elif kind in ('prosoma','abdomen'):
        proximal=[bx+w*.5,by+h*.5]; distal=[bx+w*.5,by+h*.5]
        reference_width=float(w)
    else:
        yy,xx=np.nonzero(own)
        # Estimate joint centers a few pixels inside each cut end. This
        # allows a small natural overlap rather than a visible gap at joints.
        p=bx+w*.055; q=bx+w*.945
        def mid(at):
            ys=yy[np.abs(xx-at)<=max(3,w*.035)]
            return float(np.median(ys)) if len(ys) else by+h*.5
        proximal=[p,mid(p)]; distal=[q,mid(q)]
        midcols=np.arange(int(bx+w*.25),max(int(bx+w*.75),int(bx+w*.25)+1))
        widths=[int(own[:,c].sum()) for c in midcols if 0<=c<own.shape[1]]
        reference_width=float(max(1,np.median(widths)))
    return im, dict(proximal=proximal,distal=distal,core=[bx,by,w,h],reference_width=reference_width,source_rect=[x0,y0,x1-x0,y1-y0])


def pack(parts, width=2048):
    # Deterministic shelf packing with transparent gutters; never resample.
    ordered=sorted(parts,key=lambda k:(-parts[k][0].height,k))
    x=y=row_h=0; rects={}
    for key in ordered:
        im,_=parts[key]; w,h=im.size
        if w+4>width: raise ValueError(f'{key} exceeds pack width')
        if x+w+4>width: x=0; y+=row_h; row_h=0
        rects[key]=[x+2,y+2,w,h];x+=w+4;row_h=max(row_h,h+4)
    atlas=Image.new('RGBA',(width,y+row_h))
    for key,rect in rects.items(): atlas.paste(parts[key][0],tuple(rect[:2]))
    return atlas,rects


def ron_metadata(meta):
    def arr(values):return '('+', '.join(str(v) for v in values)+')'
    rows=[]
    for name,s in meta['sprites'].items():
        rows.append(f'    (id: "{name}", rect: {arr(s["rect"])}, proximal: {arr(s["proximal"])}, distal: {arr(s["distal"])}, core: {arr(s["core"])}, reference_width: {s["reference_width"]}),')
    return '(version: 1, id: "'+meta['id']+'", sprites: [\n'+'\n'.join(rows)+'\n])\n'


def yellow(im):
    # Preserve alpha and dark details; tint only light, relatively neutral pixels.
    a=np.array(im); rgb=a[:,:,:3].astype(np.float32)
    light=rgb.mean(axis=2); chroma=rgb.max(axis=2)-rgb.min(axis=2)
    mask=np.clip((light-55)/100,0,1)*np.clip((125-chroma)/90,0,1)*(a[:,:,3]>0)
    target=rgb*np.array([1.02,.91,.27],dtype=np.float32)
    a[:,:,:3]=np.clip(rgb+(target-rgb)*mask[:,:,None],0,255).round().astype('uint8')
    return Image.fromarray(a)


def compile_display(source, output):
    """Independent optional source; preserve the 62-part manifest contract."""
    filename = 'atlas-pavao-abdomem-aberto.webp'
    path = source / filename
    if not path.is_file():
        raise FileNotFoundError(f'required courtship artwork: {path}')
    data = detect(path, 1)
    im, meta = crop(data, data[-1][0], 'abdomen')
    directory = output / 'maratus_volans_male'
    directory.mkdir(parents=True, exist_ok=True)
    im.save(directory / 'display.png', optimize=True)
    meta.update(id='abdomen.display', rect=[0, 0, *im.size],
                source_sha256=hashlib.sha256(path.read_bytes()).hexdigest())
    (directory / 'display.json').write_text(json.dumps(meta, indent=2) + '\n')
    def arr(values):
        return '(' + ', '.join(str(v) for v in values) + ')'
    (directory / 'display.ron').write_text(
        '(id: "abdomen.display", rect: ' + arr(meta['rect']) +
        ', proximal: ' + arr(meta['proximal']) + ', distal: ' + arr(meta['distal']) +
        ', core: ' + arr(meta['core']) + ', reference_width: ' + str(meta['reference_width']) + ')\n')
    print('maratus display:', im.size)


def compile_all(source, output):
    output.mkdir(parents=True,exist_ok=True)
    auxiliary=detect(source/'atlas-palpos.webp',10)
    palp_ids=sorted(auxiliary[-1],key=lambda i: auxiliary[4][i,0])
    report={}
    for idx,(species,filename) in enumerate(SOURCES.items()):
        data=detect(source/filename,60); mapping=classify(data)
        parts={name:crop(data,i,name) for name,i in mapping.items()}
        for side,i in zip('LR',palp_ids[2*idx:2*idx+2]):
            key=f'palp.{side}.retracted';parts[key]=crop(auxiliary,i,key)
        # One transverse reference per segment type preserves thicker legs and
        # the ornamented Maratus III tufts instead of normalizing them away.
        for seg in SEGMENTS:
            keys=[f'{leg}.{seg}' for leg in ROWS]
            width=float(np.median([parts[key][1]['reference_width'] for key in keys]))
            for key in keys: parts[key][1]['reference_width']=width
        atlas,rects=pack(parts)
        directory=output/species; directory.mkdir(exist_ok=True)
        atlas.save(directory/'atlas.png',optimize=True)
        sprites={key:{**parts[key][1],'rect':rects[key]} for key in sorted(parts)}
        meta={'version':1,'id':species,'sprites':sprites,'source':filename,
              'source_sha256':hashlib.sha256((source/filename).read_bytes()).hexdigest(),
              'palps_sha256':hashlib.sha256((source/'atlas-palpos.webp').read_bytes()).hexdigest(),
              'palp_pair_index':idx,'palp_extended_is_retracted_like':species=='maratus_volans_male',
              'atlas_size':list(atlas.size)}
        (directory/'sprites.json').write_text(json.dumps(meta,indent=2)+'\n')
        (directory/'sprites.ron').write_text(ron_metadata(meta))
        if species=='misumena_vatia':
            yp=yellow(atlas); assert np.array_equal(np.array(yp)[:,:,3],np.array(atlas)[:,:,3]); yp.save(directory/'yellow.png',optimize=True)
        report[species]={'source_components':60,'extra_palps':2,'packed_sprites':len(parts),'atlas_size':list(atlas.size),'alpha_pixels':int((np.asarray(atlas)[:,:,3]>0).sum())}
        print(species,report[species])
    compile_display(source, output)
    (output/'report.json').write_text(json.dumps(report,indent=2)+'\n')


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source',type=Path,default=ROOT/'assets/source')
    parser.add_argument('--output',type=Path,default=ROOT/'assets/compiled')
    args=parser.parse_args();compile_all(args.source,args.output)
