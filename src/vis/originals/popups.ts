// NOT RESPONDING: the family computer, freezing in time with the music. Nothing on this
// desktop is ever repainted, so every window that moves smears copies of itself across the
// screen. Windows are sprites stamped into a persistent low-res desktop, shown on a glass tube.
// Ported from the preview build. The simulation state lives on `this` (one object per
// running copy, made with Object.create), which TypeScript can't follow, so this file
// is not type-checked; the engine and the audio analysis it calls are.
// @ts-nocheck
import type { OriginalViz } from "./engine";
import { KIT3D } from "./kit3d";
import px400 from "./fonts/pixelify-sans-latin-400-normal.woff2?url";
import px700 from "./fonts/pixelify-sans-latin-700-normal.woff2?url";
// The sprite sheet is drawn with Pixelify Sans (SIL OFL, fonts/PixelifySans-OFL.txt), which has to be
// loaded before setup() draws it.
let fontsReady: Promise<void> | null = null;
function loadFonts() {
  return fontsReady ??= Promise.all([["400", px400], ["700", px700]].map(async ([w, u]) => {
    const f = new FontFace("Pixelify Sans", `url(${u})`, { weight: w });
    document.fonts.add(await f.load());
  })).then(() => {}, () => {});
}
const SW = 640, SH = 360, AT = 1024;
const SVS = `layout(location=0) in vec4 aP;layout(location=1) in vec2 aC;out vec2 vU;out vec2 vC;void main(){vU=aP.zw;vC=aC;gl_Position=vec4(aP.xy*vec2(2.,-2.)+vec2(-1.,1.),0.,1.);}`;
const SFS = `in vec2 vU;in vec2 vC;uniform sampler2D tAt;
vec3 hsv(float h,float s,float v){vec3 k=clamp(abs(fract(h+vec3(0.,.667,.333))*6.-3.)-1.,0.,1.);return v*mix(vec3(1.),k,s);}
void main(){vec4 c=texelFetch(tAt,ivec2(vU*${AT}.),0);if(c.a<.4)discard;c.rgb/=c.a;
 float key=step(c.g,.06)*step(abs(c.r-c.b),.05)*step(.12,c.r);if(key>.5){float k=(c.r-.2)/.8;c.rgb=hsv(vC.x+k*.13,.95,.45+.55*k);}   // title bars are dyed per window
 else if(abs(c.r-c.g)<.03&&c.b>c.r+.01&&c.r>.6)c.rgb*=mix(vec3(1.),hsv(vC.x,.62,.95),.85);
 O=vec4(c.rgb*vC.y,vC.y);}`;
const WALL = `uniform float uK,uSeed;uniform sampler2D tOld;uniform float uCut;
float by(vec2 p){ivec2 q=ivec2(p)&3;int m[16]=int[16](0,8,2,10,12,4,14,6,3,11,1,9,15,7,13,5);return(float(m[q.x+q.y*4])+.5)/16.;}
void main(){vec2 p=gl_FragCoord.xy;vec2 b=floor(p/vec2(32.,20.));if(hash(b+uSeed)>uCut){O=texelFetch(tOld,ivec2(p),0);return;} // reboot: blocks of the new wallpaper land
 vec2 u=p/vec2(${SW}.,${SH}.);float d=by(p);vec3 c;
 if(uK<1.){float g=floor(u.y*7.+d)/7.;c=mix(vec3(1.,.42,.35),vec3(.16,.05,.42),g);float s=length((u-vec2(.5,.36))*vec2(1.78,1.));if(s<.21&&mod(p.y,floor(3.+u.y*0.+ (0.62-u.y)*14.))>1.5)c=mix(vec3(1.,.25,.55),vec3(1.,.85,.25),floor((u.y-.15)*2.4*5.+d)/5.);
  float h=.17+.05*noise(vec2(floor(p.x/4.)*.11,1.))+.03*noise(vec2(floor(p.x/4.)*.4,5.));if(u.y<h)c=vec3(.10,.02,.22);}
 else if(uK<2.){vec2 t=mod(p+vec2(mod(floor(p.y/48.),2.)*24.,0.),48.)-24.;float r=length(t),a=atan(t.x,t.y);float s=r-(8.+6.*abs(fract(a/TAU*5.)-.5)*2.*1.4-4.);c=vec3(.02,.12,.24);if(s<0.)c=vec3(.05,.42,.52);else if(s<2.)c=vec3(.0,.24,.38);}
 else if(uK<3.){vec2 q=u*vec2(6.,5.);float n=noise(q+1.)*.6+noise(q*2.3)*.3+noise(q*5.)*.15;n=floor(n*5.+d)/5.;c=mix(vec3(.20,.48,.92),vec3(.96,.98,1.),smoothstep(.45,.75,n));}
 else{vec2 t=floor(p/16.);float k=mod(t.x+t.y,2.);c=mix(vec3(.10,.02,.16),vec3(.30,.03,.32),k);vec2 f=mod(p,16.)-8.;if(length(f)<3.)c=mix(vec3(.95,.25,.6),vec3(.2,.9,.8),k);}
 O=vec4(c,1.);}`;
const CRT = `uniform sampler2D tD;uniform vec4 uDeg;uniform float uK0;
vec3 px(vec2 u){vec2 s=vec2(${SW}.,${SH}.),p=u*s-.5,f=fract(p);f=smoothstep(.22,.78,f);return texture(tD,(floor(p)+f+.5)/s).rgb;} // sharp pixels, soft seams
void main(){vec2 v=gl_FragCoord.xy/uRes,d=v*2.-1.;vec2 c=d*(1.+vec2(.028,.038)*d.yx*d.yx);c*=1.006;
 float g=uDeg.x;vec2 w=vec2(sin(c.y*7.+uDeg.y*34.),cos(c.x*6.+uDeg.y*29.))*.030*g;w+=c*.02*g*sin(uDeg.y*40.);     // the degauss clunk
 vec2 u=(c+w)*.5+.5;float ab=.0009+.012*g;vec3 o=vec3(px(u+vec2(ab,0.)).r,px(u).g,px(u-vec2(ab,0.)).b);
 vec3 t=.5+.5*cos(TAU*(c.x*.5+c.y*.35+uDeg.y*1.2+vec3(0.,.33,.67)));o=mix(o,o*t*1.8+t*.06,g*.75);
 o=o*o;                                                                    // to light
 float sl=sin(u.y*${SH}.*TAU-1.57)*.5+.5;o*=mix(1.,.62+.55*sl,.6);float m=mod(gl_FragCoord.x,3.);o*=mix(vec3(1.),vec3(m<1.?1.25:.85,m>=1.&&m<2.?1.25:.85,m>=2.?1.25:.85),.35);
 vec2 e=smoothstep(vec2(1.004),vec2(.990),abs(c));float in_=e.x*e.y;o*=in_*(1.-.28*dot(d*d,d*d)*.5);
 float gl=smoothstep(.55,.0,length((v-vec2(.20,.86))*vec2(1.,1.9)))*.05;o+=vec3(.75,.85,1.)*gl*in_;o+=vec3(.010,.010,.012)*(1.-in_);
 O=vec4(o*(1.25+uK0*.12),1.);}`;
const FIN = `uniform sampler2D tScn,tBl;void main(){vec2 uv=gl_FragCoord.xy/uRes;vec3 c=texture(tScn,uv).rgb+texture(tBl,uv).rgb*.42;c=1.-exp(-c*1.4);c=mix(vec3(dot(c,vec3(.3,.59,.11))),c,1.15);O=vec4(sqrt(clamp(c,0.,1.)),1.);}`;
// ---- sprite sheet, drawn once ----
function sheet() {
  const cv = document.createElement('canvas'); cv.width = cv.height = AT; const x = cv.getContext('2d'), S = {}; x.letterSpacing = '0.2px'; // also stops this font joining f and i
  let cx = 2, cy = 2, row = 0;
  const F = (n, b) => { x.font = `${b ? 700 : 400} ${n}px "Pixelify Sans", monospace`; }, T = (s, a, b, c = '#101018', al = 'left') => { x.fillStyle = c; x.textAlign = al; x.fillText(s, Math.round(a), Math.round(b)); };
  const face = '#c9c9d4';
  const bev = (a, b, w, h, up = true, f = face) => { x.fillStyle = f; x.fillRect(a, b, w, h); x.fillStyle = up ? '#fbfbff' : '#6e6e80'; x.fillRect(a, b, w, 1); x.fillRect(a, b, 1, h); x.fillStyle = up ? '#4c4c5c' : '#f4f4fb'; x.fillRect(a, b + h - 1, w, 1); x.fillRect(a + w - 1, b, 1, h); };
  const btn = (s, a, b, w = 58) => { x.fillStyle = '#101018'; x.fillRect(a - 1, b - 1, w + 2, 19); bev(a, b, w, 17); F(11); T(s, a + w / 2, b + 12, '#101018', 'center'); };
  const put = (n, w, h) => { if (cx + w + 2 > AT) { cx = 2; cy += row + 2; row = 0; } const r = S[n] = { x: cx, y: cy, w, h }; cx += w + 2; row = Math.max(row, h); if (cy + h > AT) throw new Error('sheet full'); return r; };
  const win = (n, title, w, h, draw) => { const r = put(n, w, h); x.save(); x.translate(r.x, r.y); x.beginPath(); x.rect(0, 0, w, h); x.clip(); bev(0, 0, w, h); bev(1, 1, w - 2, h - 2);
    const g = 14; for (let i = 0; i < g; i++) { const k = Math.round(50 + 205 * i / (g - 1)); x.fillStyle = `rgb(${k},0,${k})`; x.fillRect(3 + Math.floor((w - 6) * i / g), 3, Math.ceil((w - 6) / g) + 1, 16); }
    x.fillStyle = face; x.fillRect(w - 3, 3, 2, 16); F(12, true); T(title, 8, 15, '#fff'); bev(w - 18, 5, 12, 12); x.fillStyle = '#101018'; for (let i = 0; i < 6; i++) { x.fillRect(w - 15 + i, 8 + i, 1, 1); x.fillRect(w - 10 - i, 8 + i, 1, 1); x.fillRect(w - 14 + i, 8 + i, 1, 1); } draw(w, h); x.restore(); };
  const bang = (a, b) => { x.fillStyle = '#ffd21f'; x.beginPath(); x.moveTo(a, b - 14); x.lineTo(a + 15, b + 12); x.lineTo(a - 15, b + 12); x.fill(); x.fillStyle = '#101018'; x.fillRect(a - 1, b - 5, 3, 9); x.fillRect(a - 1, b + 6, 3, 3); };
  const stop = (a, b) => { x.fillStyle = '#e01030'; x.beginPath(); x.arc(a, b, 14, 0, 7); x.fill(); x.strokeStyle = '#fff'; x.lineWidth = 4; x.beginPath(); x.moveTo(a - 5, b - 5); x.lineTo(a + 5, b + 5); x.moveTo(a + 5, b - 5); x.lineTo(a - 5, b + 5); x.stroke(); };
  const bar = (a, b, w, k, c = '#2030c8') => { bev(a, b, w, 15, false, '#fff'); x.fillStyle = c; for (let i = 0; i < Math.floor((w - 4) / 8 * k); i++) x.fillRect(a + 3 + i * 8, b + 3, 6, 9); };
  win('err', 'Error', 214, 88, () => { stop(26, 44); F(12); T('The error finished', 50, 40); T('without any errors.', 50, 54); btn('OK', 78, 64); });
  win('mom', 'Dial-Up Networking', 240, 92, () => { bang(26, 44); F(12); T('You have been disconnected.', 48, 40); T('Reason: Mom needs the phone', 48, 55); btn('Redial', 50, 67); btn('Moooom!', 118, 67); });
  win('dl', '99% complete', 236, 92, () => { F(12); T('summer_jam_FINAL(2).mp3', 12, 36); bar(12, 43, 212, .97); T('Time left: 3 days, 11 hours', 12, 74); btn('Cancel', 168, 67); });
  win('chat', 'xX_sk8r_4_life_Xx', 200, 134, (w) => { bev(6, 23, w - 12, 72, false, '#ffffff'); F(11); T('sk8r_4_life:', 11, 36, '#d01030'); T('hey', 80, 36); T('sk8r_4_life:', 11, 49, '#d01030'); T('sup', 80, 49); T('u:', 11, 62, '#2030c8'); T('nm u', 26, 62); T('sk8r_4_life:', 11, 75, '#d01030'); T('nm', 80, 75); T('u: brb dinner', 11, 88, '#2030c8'); bev(6, 98, w - 12, 14, false, '#ffffff'); T('lol|', 11, 109); btn('Send', w - 66, 114, 58); });
  win('mill', 'YOU WIN!!!', 224, 118, (w, h) => { x.fillStyle = '#ffe81f'; x.fillRect(3, 19, w - 6, h - 22); x.fillStyle = '#ff2a7a'; for (let i = 0; i < 12; i++) { x.beginPath(); x.moveTo(w / 2, 66); const a = i / 12 * 6.283; x.lineTo(w / 2 + 160 * Math.cos(a), 66 + 160 * Math.sin(a)); x.lineTo(w / 2 + 160 * Math.cos(a + .26), 66 + 160 * Math.sin(a + .26)); x.fill(); } x.fillStyle = face; x.fillRect(0, h - 3, w, 2); x.fillStyle = '#fff'; x.fillRect(16, 32, w - 32, 50); F(16, true); T('CONGRATULATIONS!', w / 2, 49, '#c00a3a', 'center'); F(12); T('You are visitor', w / 2, 62, '#101018', 'center'); F(13, true); T('1,000,000', w / 2, 76, '#2030c8', 'center'); btn('CLAIM PRIZE', w / 2 - 48, 91, 96); });
  win('burn', 'Burning disc', 220, 96, () => { x.fillStyle = '#7ac8ff'; x.beginPath(); x.arc(27, 47, 15, 0, 7); x.fill(); x.fillStyle = '#ff9ad8'; x.beginPath(); x.moveTo(27, 47); x.arc(27, 47, 15, .3, 1.3); x.fill(); x.fillStyle = '#d8ffb0'; x.beginPath(); x.moveTo(27, 47); x.arc(27, 47, 15, 3.4, 4.4); x.fill(); x.fillStyle = face; x.beginPath(); x.arc(27, 47, 4, 0, 7); x.fill(); F(12); T('Track 11 of 18', 52, 40); bar(52, 46, 156, .62, '#e0601a'); T('Nobody touch ANYTHING.', 52, 76); });
  win('mem', 'Out of Memory', 232, 84, () => { bang(26, 42); F(12); T('Not enough memory to', 50, 38); T('show the whole error mess', 50, 52); btn('OK', 80, 60); });
  win('vir', 'Virus Scan', 212, 90, () => { F(12); T('Found: 1 virus', 14, 38, '#c00a3a'); T('It seems nice.', 14, 53); btn('Delete', 40, 64); btn('Keep', 112, 64); });
  win('away', 'Away Message', 206, 96, (w) => { bev(8, 25, w - 16, 44, false, '#1a0a3a'); F(12); T('~*~ gOnE 2 tHe mAlL ~*~', w / 2, 42, '#ff7ad0', 'center'); T('leave 1 <3', w / 2, 58, '#7af0ff', 'center'); btn("I'm Back", w / 2 - 34, 73, 68); });
  win('essay', 'essay_v7_REAL.doc', 236, 88, () => { bang(26, 42); F(12); T('Save changes? (Due in 4 min)', 48, 38); T('It is still only the title.', 48, 52); btn('Yes', 24, 64); btn('No', 90, 64); btn('Panic', 156, 64); });
  win('page', 'My Home Page!!1!', 210, 128, (w, h) => { x.fillStyle = '#12083a'; x.fillRect(3, 19, w - 6, h - 22); const r = [3, 9, 1, 7, 5, 2, 8]; for (let i = 0; i < 46; i++) { x.fillStyle = ['#fff', '#8af', '#fa8'][i % 3]; x.fillRect(5 + (i * 67) % (w - 12), 21 + (i * 41 + r[i % 7]) % (h - 28), 1, 1); } F(14, true); T('WELCOME!!!', w / 2, 38, '#5cff5c', 'center'); for (let i = 0; i < 24; i++) { x.fillStyle = i % 2 ? '#101018' : '#ffd21f'; x.fillRect(8 + i * 8, 46, 8, 9); } F(11, true); T('UNDER CONSTRUCTION', w / 2, 68, '#ffd21f', 'center'); F(11); T('sign my guestbook', w / 2, 84, '#6ab0ff', 'center'); x.fillStyle = '#000'; x.fillRect(w / 2 - 38, 92, 76, 18); F(14, true); T('0000042', w / 2, 106, '#ff3a3a', 'center'); });
  win('buddy', 'Helper', 220, 98, () => { x.fillStyle = '#3a4ae0'; x.fillRect(14, 32, 44, 46); x.fillStyle = '#c9d0e8'; x.fillRect(22, 32, 28, 14); x.fillStyle = '#3a4ae0'; x.fillRect(41, 34, 5, 10); x.fillStyle = '#fff'; x.fillRect(20, 52, 32, 26); x.fillStyle = '#101018'; x.fillRect(27, 57, 4, 6); x.fillRect(41, 57, 4, 6); x.fillRect(29, 69, 14, 2); x.fillRect(27, 67, 2, 2); x.fillRect(43, 67, 2, 2); F(12); T('Looks like you are', 70, 40); T('dancing. Need help?', 70, 54); btn('No', 70, 66, 50); btn('Yes', 128, 66, 50); });
  win('hush', 'Are you still there?', 232, 90, () => { F(12); T('The music stopped.', 16, 40); T('Is it past your bedtime?', 16, 55); btn('5 more min', 74, 64, 84); });
  const cur = put('cur', 13, 20); ['X', 'XX', 'X.X', 'X..X', 'X...X', 'X....X', 'X.....X', 'X......X', 'X.......X', 'X........X', 'X.....XXXXX', 'X..X..X', 'X.X X..X', 'XX  X..X', 'X    X..X', '     X..X', '      XX'].forEach((l, j) => [...l].forEach((c, i) => { if (c !== ' ') { x.fillStyle = c === 'X' ? '#101018' : '#fff'; x.fillRect(cur.x + i, cur.y + j, 1, 1); } }));
  for (let k = 0; k < 3; k++) { const s = put('sp' + k, 9, 9); x.fillStyle = ['#ffffff', '#ffe81f', '#ff8ae0'][k]; const L = 4 - k; x.fillRect(s.x + 4, s.y + 4 - L, 1, 2 * L + 1); x.fillRect(s.x + 4 - L, s.y + 4, 2 * L + 1, 1); x.fillRect(s.x + 3, s.y + 3, 3, 3); }
  const hg = put('hour', 15, 22); x.save(); x.translate(hg.x, hg.y); x.fillStyle = '#101018'; x.fillRect(0, 0, 15, 3); x.fillRect(0, 19, 15, 3); x.fillStyle = '#fff'; for (let i = 0; i < 8; i++) { x.fillRect(2 + i * .65, 3 + i, 11 - i * 1.3, 1); x.fillRect(2 + i * .65, 18 - i, 11 - i * 1.3, 1); } x.fillStyle = '#e0601a'; x.fillRect(5, 7, 5, 3); x.fillRect(4, 15, 7, 4); x.restore();
  const icon = (n, label, f) => { const r = put(n, 76, 46); x.save(); x.translate(r.x, r.y); f(); F(11); for (const [a, b] of [[1, 1], [-1, 1], [0, 2]]) T(label, 38 + a, 41 + b, '#101018', 'center'); T(label, 38, 41, '#ffffff', 'center'); x.restore(); };
  icon('i0', 'My Mixes', () => { x.fillStyle = '#101018'; x.fillRect(20, 5, 36, 25); x.fillStyle = '#ffce3a'; x.fillRect(21, 9, 34, 20); x.fillRect(21, 6, 14, 4); x.fillStyle = '#ffe89a'; x.fillRect(22, 11, 32, 2); });
  icon('i1', 'homework', () => { x.fillStyle = '#101018'; x.fillRect(25, 2, 26, 29); x.fillStyle = '#e8e8f4'; x.fillRect(26, 3, 24, 27); x.fillStyle = '#5a6ac8'; for (let i = 0; i < 6; i++) x.fillRect(29, 7 + i * 4, 18 - (i * 5) % 7, 1); });
  icon('i2', 'dont open', () => { x.fillStyle = '#101018'; x.fillRect(26, 8, 24, 23); x.fillRect(23, 4, 30, 4); x.fillStyle = '#9ab0b8'; x.fillRect(27, 9, 22, 21); x.fillStyle = '#5a7078'; for (let i = 0; i < 4; i++) x.fillRect(30 + i * 5, 11, 2, 17); });
  const tb = put('task', SW, 24); x.save(); x.translate(tb.x, tb.y); bev(0, 0, SW, 24); bev(3, 3, 62, 18); x.fillStyle = '#d90429'; x.fillRect(9, 7, 9, 9); F(13, true); T('Begin', 23, 16); ['mixes', 'chat (9)', 'essay', 'downloads'].forEach((s, i) => { bev(74 + i * 98, 3, 94, 18, i !== 1); F(11); T(s, 82 + i * 98, 15); }); bev(SW - 66, 3, 62, 18, false); F(12); T('11:58 PM', SW - 35, 16, '#101018', 'center'); x.restore();
  return { cv, S };
}
const KINDS = ['err', 'mom', 'dl', 'chat', 'mill', 'burn', 'mem', 'vir', 'away', 'essay', 'page', 'buddy'];
const viz: OriginalViz = {
  prepare: loadFonts,
  title: 'Not Responding', keeps: ['desk'],
  setup(E) {
    const gl = E.gl, { cv, S } = sheet(); this.S = S; this.at = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, this.at); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true); gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, cv); gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    E.buffer('desk', SW, SH, false); E.buffer('view', SW, SH, false); E.buffer('scn', E.W, E.H); E.program('spr', SFS, SVS, [['aP', 4], ['aC', 2]]); E.program('wall', WALL); E.program('copy', 'uniform sampler2D tA;void main(){O=texelFetch(tA,ivec2(gl_FragCoord.xy),0);}'); E.program('crt', CRT); E.program('fin', FIN); KIT3D.bloomInit(E);
    let s = 9; this.r = () => (s = (s * 16807) % 2147483647) / 2147483647; this.wall = 0; this.cut = 1; this.k = 0; this.n = 0; this.since = 0; this.hue = .92; this.deg = 0; this.dt0 = 9; this.fall = []; this.pops = []; this.sp = []; this.ph = 0; this.path = 0; this.pa = 0; this.sil = 0; this.drag = 'chat'; this.icons = true; this.last = null; this.slams = 0; this.amp = 0;
  },
  put(v, n, x, y, hue = 0, a = 1) { const s = this.S[n]; x = Math.round(x); y = Math.round(y); const x0 = x / SW, y0 = 1 - 0, C = (i, j) => [(x + i * s.w) / SW, 1 - (y + j * s.h) / SH, (s.x + i * s.w) / AT, (s.y + j * s.h) / AT, hue, a].map((q, k) => k === 1 ? 1 - q : q); for (const [i, j] of [[0, 0], [1, 0], [1, 1], [0, 0], [1, 1], [0, 1]]) v.push(...C(i, j)); },
  next() { this.k = (this.k + 5) % 12; return KINDS[this.k]; },
  /** where the stuck mouse is dragging the window */
  way(p, k) { const c = Math.cos, s = Math.sin; return [[.5 + .40 * s(p), .47 + .36 * s(2 * p + .6)], [.5 + (.10 + .32 * (.5 + .5 * s(p * .21))) * c(p * 1.7) * 1.1, .46 + (.10 + .30 * (.5 + .5 * s(p * .21))) * s(p * 1.7) * 1.2], [.5 + .40 * s(p * .5), .46 + .13 * s(p * 3) + .22 * s(p * .77)], [.5 + .38 * c(p) * c(p * .37), .46 + .36 * s(p) * c(p * .37 + .4)]][k]; },
  frame(E, a, t, dt) {
    dt = Math.min(dt, 1 / 30); // keep a stall from flinging the motion
    const S = this.S, r = this.r, live = 1 - a.sil, v = []; this.since += dt; const hit = a.hit > .12, slam = a.slam > .5, beat = hit || (this.since > .9 && live > .5 && a.mid > .15); this.hue += dt * (.05 + .22 * a.mid) * live; this.dt0 += dt;
    if (this.cut >= 1 && this.icons) { this.icons = false; ['i0', 'i1', 'i2'].forEach((n, i) => this.put(v, n, 8, 12 + i * 56)); }
    if (beat) {
      this.since = 0; this.n++; if (this.n % 3 === 0) this.drag = this.next(); if (this.n % 7 === 0) { this.path = (this.path + 1) % 4; this.pa = 0; }
      if (slam || this.n > 22) { // the big freeze: everything falls off the desktop and bounces away
        this.n = 0; this.slams++; this.dt0 = 0; if (this.slams % 2 === 0) { this.wall = (this.wall + 1) % 4; this.cut = 0; this.icons = true; this.seed = r() * 99; }
        for (let i = 0; i < 7; i++) { const k = this.next(), d = i % 2 ? 1 : -1; this.fall.push({ k, x: SW * (.5 + (r() - .5) * .7) - S[k].w / 2, y: -S[k].h * .4 - r() * 60, vx: d * (90 + 190 * r()), vy: 40 * r(), h: i / 7 + this.hue, w: i * .10 }); }
      } else { const k = this.next(), c = 1 + (a.hit > .6 ? 2 : 0) + (r() < .3 ? 1 : 0), x = r() * (SW - S[k].w), y = r() * (SH - 40 - S[k].h); this.pops.push({ k, x, y, n: c, t: 0, h: this.hue + r() * .5, dx: r() < .5 ? -14 : 14 }); }
    }
    if (this.cut < 1) this.cut = Math.min(1, this.cut + dt * 2.2);
    // one stuck drag, always smearing with the tune
    const ox = this.ph, sp = (.35 + 3.0 * a.mid + 2.2 * a.kick) * live; this.pa = Math.min(1, this.pa + dt * 1.5); this.ph += dt * sp; const K = S[this.drag], pos = p => { const A = this.way(p, this.path), B = this.way(p, (this.path + 3) % 4), k = this.pa * this.pa * (3 - 2 * this.pa); return [(B[0] + (A[0] - B[0]) * k) * SW, (B[1] + (A[1] - B[1]) * k) * SH]; };
    if (live > .3) for (let i = 1; i <= 5; i++) { const p = ox + (this.ph - ox) * i / 5, q = pos(p); this.put(v, this.drag, q[0] - K.w / 2, q[1] - K.h / 2, this.hue + p * .10); }
    const q = pos(this.ph);
    for (const p of this.pops) { p.t += dt; while (p.n > 0 && p.t > 0) { this.put(v, p.k, p.x, p.y, p.h); p.x += p.dx; p.y += 13; p.h += .07; p.n--; p.t -= .07; } } this.pops = this.pops.filter(p => p.n > 0);
    for (const f of this.fall) { f.w -= dt; if (f.w > 0) continue; for (let i = 0; i < 3; i++) { const h = dt / 3; f.vy += 620 * h; f.x += f.vx * h; f.y += f.vy * h; const fl = SH - 24 - S[f.k].h; if (f.y > fl) { f.y = fl; f.vy = -Math.abs(f.vy) * .80; } this.put(v, f.k, f.x, f.y, f.h + f.x * .0009); } } this.fall = this.fall.filter(f => f.x > -260 && f.x < SW + 20 && this.dt0 < 3.1 && a.sil < .4);
    // silence: one polite question
    if (a.sil > .8 && !this.asked) { this.asked = true; this.put(v, 'hush', SW / 2 - 116, SH / 2 - 60, .92); } if (a.sil < .3) this.asked = false;
    if (this.cut < 1) E.pass('wall', 'desk', { tOld: 'desk' }, { uK: this.wall, uSeed: this.seed || 1, uCut: this.cut }); else if (!this.last) { this.last = 1; E.pass('wall', 'desk', { tOld: 'desk' }, { uK: 0, uSeed: 1, uCut: 2 }); }
    if (v.length) E.draw('spr', 'desk', new Float32Array(v), { tAt: this.at }, {}, 'over');
    // glitter falling off the cursor, on the high notes
    const cx = live > .3 ? q[0] + K.w / 2 - 12 : SW / 2 + 40 + 30 * Math.sin(t), cy = live > .3 ? q[1] - K.h / 2 + 10 : SH / 2 + 30; if (r() < .25 + 1.6 * a.high) for (let i = 0; i < 2; i++) this.sp.push({ x: cx + r() * 10, y: cy + r() * 10, vx: (r() - .5) * 70, vy: -20 - 50 * r(), t: 0, l: .4 + .7 * r() });
    for (const s of this.sp) { s.t += dt; s.vy += 160 * dt; s.x += s.vx * dt; s.y += s.vy * dt; } this.sp = this.sp.filter(s => s.t < s.l).slice(-70);
    this.deg = this.dt0 < 1.3 ? Math.exp(-this.dt0 * 3.4) : 0;
    const o = []; for (const s of this.sp) this.put(o, 'sp' + Math.min(2, Math.floor(s.t / s.l * 3)), s.x - 4, s.y - 4); this.put(o, 'task', 0, SH - 24); this.put(o, a.sil > .5 || this.dt0 < .8 ? 'hour' : 'cur', cx, cy);
    E.pass('copy', 'view', { tA: 'desk' }); E.draw('spr', 'view', new Float32Array(o), { tAt: this.at }, {}, 'over');
    E.pass('crt', 'scn', { tD: 'view' }, { uDeg: [this.deg, Math.min(this.dt0, 2), 0, 0], uK0: a.kick }); KIT3D.bloom(E, 'scn', .45, 1); E.pass('fin', null, { tScn: 'scn', tBl: 'bl' });
  },
};

export default viz;
