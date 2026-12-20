(() => {
'use strict';
const canvas = document.querySelector('canvas');
const gl = canvas.getContext('webgl2', {
  antialias:false, preserveDrawingBuffer:false, powerPreference:'low-power',
  alpha:false, depth:false, stencil:false
});
if (!gl) return;

const vertex = `#version 300 es
void main(){
  vec2 p = vec2((gl_VertexID<<1)&2,gl_VertexID&2);
  gl_Position = vec4(p*2.-1.,0.,1.);
}`;

const fragment = `#version 300 es
precision highp float;
uniform vec4 rect;
uniform float time, night, altitude;
uniform vec3 sky, haze, light, rock, ink, lake, sail;
out vec4 pixel;

float hash(vec2 p){
  vec2 q=fract(p*vec2(.75487766,.56984029));
  return fract(52.982*fract(dot(q,q+vec2(19.19,37.71))));
}
float ridge(float x){
  float i=floor(x);
  return mix(hash(vec2(i,7)),hash(vec2(i+1.,7)),fract(x));
}
float disk(vec2 p,float radius){
  return step(dot(p,p),radius*radius);
}

// Flat-bottomed banks of wind-sheared cloud.
float cloud(vec2 p,float scale){
  p/=scale;
  float cell=floor(p.x);
  float x=fract(p.x)-.5;
  float y=p.y-.06*hash(vec2(cell,9));
  float top=.042-abs(x+.04)*.16+.017*ridge(p.x*29.);
  return step(abs(y-.007),.007+max(0.,top)*.28)*step(0.,top+.006)
        +step(.0,y)*step(y,top);
}
vec3 air(vec2 p){
  vec3 c=mix(haze,sky,smoothstep(.015,.63,p.y));
  vec2 cell=p*32.;
  vec2 id=floor(cell);
  float seed=hash(id);
  vec2 star=fract(cell)-.15-.7*vec2(hash(id+8.),hash(id+31.));
  c=mix(c,light,night*step(.88,seed)*disk(star,.024+.021*seed)*(.65+.25*sin(time*.65+seed*80.)));
  vec2 d=p-vec2(.284,altitude);
  c=mix(c,light,.32*exp(-dot(d,d)*42.));
  c=mix(c,light,disk(d,.068));
  float veil=cloud(p-vec2(time*.008,.31),1.08);
  veil+=cloud(p-vec2(time*.005+.53,.205),.71);
  return mix(c,mix(haze,light,.72),min(1.,veil)*.76);
}

// Folded faces on either side of the summit.
vec3 mountain(vec3 c,vec2 p,float center,float height,float width){
  float x=(p.x-center)/width;
  float edge=height*(1.-abs(x))+.022*(ridge(p.x*27.)-.5)+.009*ridge(p.x*79.);
  if(p.y>edge) return c;
  float depth=height-p.y;
  float seam=x+.41*depth+.085*(ridge(p.y*21.)-.5);
  float sun=step(0.,seam);
  float facet=step(.48,ridge(x*5.+depth*sign(x)*9.));
  float snow=step(.72*height+.054*(ridge(x*13.+p.y*8.)-.5),p.y);
  vec3 face=mix(rock,haze,.09+.31*sun+.11*facet);
  vec3 cap=mix(mix(rock,light,.42),light,.13*facet+.82*sun);
  return mix(mix(face,cap,snow),haze,.46*(1.-smoothstep(.01,.23,p.y)));
}
float shore(vec2 p,float side,float offset){
  float x=p.x*side;
  float h=min(.255,(x-offset)*.28)+.028*ridge(x*8.);
  float k=x*55.;
  float tree=(.024+.064*hash(vec2(floor(k),side)))*(1.-2.*abs(fract(k)-.5));
  tree=max(tree,.027*ridge(x*97.));
  return h+tree*smoothstep(offset,offset+.32,x);
}
vec3 landscape(vec2 p){
  vec3 c=air(p);
  if(p.y>.395) return c;
  float farEdge=.07+.15*ridge(p.x*3.7)+.034*ridge(p.x*21.);
  if(p.y<farEdge) c=mix(haze,rock,.34);
  c=mountain(c,p,-.51,.286,.40);
  c=mountain(c,p,.58,.255,.38);
  c=mountain(c,p,-.214,.368,.424);
  c=mountain(c,p,.035,.232,.31);
  if(p.y<.026+.079*ridge(p.x*5.)+.012*ridge(p.x*43.))
    c=mix(rock,haze,.18);
  if(p.y<shore(p,-1.,.15)) c=mix(ink,rock,.42);
  if(p.y<shore(p,1.,.314)) c=mix(ink,rock,.22);
  return c;
}

vec3 boat(vec3 c,vec2 p){
  if(abs(p.x)>.13 || p.y<0. || p.y>.243) return c;
  if(abs(p.x)<.002 && p.y<.234) c=ink;
  float v=(p.y-.042)/.18;
  if(v>0. && v<1.){
    float bow=(1.-v)*(.091+.09*v);
    if(p.x<-.005 && -p.x<bow && v>.11*(-p.x/.1))
      c=mix(sail,light,.13*step(-bow*.69,p.x)+.14*step(.72,v));
    if(p.x>.005 && p.x<.098*(.9-v) && v>.17*p.x/.09)
      c=mix(light,sail,.22*step(.055,p.x+v*.06));
  }
  if(p.y<.034 && p.y>.017 && abs(p.x+.025)<.033) c=light;
  if(p.y<.024 && abs(p.x-.006)<.082+p.y*1.42)
    c=mix(ink,sail,.79*step(.018,p.y));
  if(p.y>.22 && p.y<.242 && p.x<0. && p.x>-.045+.045*abs(p.y-.231)/.011) c=sail;
  return c;
}
void main(){
  vec2 p=(gl_FragCoord.xy-rect.xy-rect.zw*vec2(.5,.38))/min(rect.w,rect.z/.96);
  vec2 origin=vec2(.103+.054*sin(time*.051),-.132+.002*sin(time*1.2));
  vec3 c;
  if(p.y>=0.){
    c=landscape(p);
  }else{
    float z=-p.y;
    float row=floor(280.*log(1.+z));
    float seed=hash(vec2(row,2));
    float wave=sin(24.*p.x+seed*64.+time*.72);
    vec2 shift=vec2(wave*(.005+.075*z),(seed-.5)*(.009+.115*z));
    vec2 reflected=vec2(p.x,z*.88)+shift;
    c=mix(landscape(reflected),lake,.36+.52*smoothstep(.0,.46,z));
    c=mix(c,light,.64*step(abs(reflected.x-.284),.012+seed*.087)*step(.59,seed));
    c=mix(c,haze,.36*step(.82,wave)*step(.69,seed));
    if(p.y<origin.y){
      vec2 mirror=vec2(p.x-origin.x,origin.y-p.y)+shift;
      c=mix(c,boat(c,mirror),.57);
    }
    if(abs(p.y-origin.y+.003)<.004 && abs(p.x-origin.x)<.14+.06*wave) c=ink;
  }
  c=boat(c,p-origin);
  float grain=(hash(floor(gl_FragCoord.xy))-.5)*.054;
  pixel=vec4(max(c+grain,vec3(44.,59.,94.)/255.*smoothstep(.2,.8,night)),1.);
}`;

const params = new URLSearchParams(location.search);
const fixed = /^([01]\d|2[0-3]):([0-5]\d)$/.exec(params.get('t'));
const speed = Number(params.get('hiz'));
const fps = Number(params.get('fps'));
const interval = 1000 / (fps > 0 ? Math.min(fps,30) : 30);
const epoch = Date.now();
function localHour(ms) {
  const d = new Date(ms);
  return d.getHours()+d.getMinutes()/60+d.getSeconds()/3600+d.getMilliseconds()/3600000;
}
const start = fixed ? +fixed[1]+fixed[2]/60 : localHour(epoch);
function hour() {
  if (speed > 0 && Number.isFinite(speed)) return (start+(Date.now()-epoch)*speed/3600000)%24;
  return fixed ? start : localHour(Date.now());
}

// Wada swatches in display sRGB. Mix light in linear space.
const decode = x => x<=.04045 ? x/12.92 : ((x+.055)/1.055)**2.4;
const encode = x => x<=.0031308 ? 12.92*x : 1.055*x**(1/2.4)-.055;
const mix = (a,b,f) => a.map((x,i)=>x+(b[i]-x)*f);
const [blue,deep,mint,lemon,orange,red,slate] =
  ['4f8fe6','0d2b52','a6e6db','fff59e','ff5200','a10b2b','1b3644']
    .map(hex=>hex.match(/../g).map(v=>decode(parseInt(v,16)/255)));
const cream = mix(lemon,mint,.39);
const coral = mix(red,orange,.54);
const violet = mix(deep,red,.21);
const duskBlue = mix(deep,blue,.14);
const names = ['sky','haze','light','rock','ink','lake','sail'];
const day = [mix(blue,mint,.26),mix(mint,cream,.63),cream,
  mix(slate,blue,.48),mix(slate,deep,.25),mix(blue,mint,.45),coral];
const dawn = [mix(blue,violet,.52),mix(cream,coral,.34),lemon,
  mix(violet,blue,.36),violet,mix(mint,violet,.42),coral];
const gold = [mix(blue,violet,.56),mix(orange,cream,.53),lemon,
  mix(red,blue,.46),violet,mix(violet,orange,.4),mix(red,orange,.8)];
const dusk = [mix(violet,blue,.13),mix(violet,coral,.45),mix(cream,orange,.42),
  mix(violet,blue,.21),violet,mix(violet,blue,.24),mix(red,orange,.37)];
const night = [mix(deep,blue,.09),mix(duskBlue,mint,.22),mix(mint,cream,.46),
  mix(deep,blue,.24),mix(deep,mint,.035),duskBlue,mix(red,blue,.39)];
const keys = [[0,night,1,.405],[5,night,1,.405],[6.5,dawn,0,.19],
  [8,day,0,.43],[17.5,day,0,.43],[18.75,gold,0,.178],
  [20,dusk,.42,.233],[21.5,night,1,.405],[24,night,1,.405]];

let program, u;
function init() {
  program = gl.createProgram();
  for (const [type,src] of [[gl.VERTEX_SHADER,vertex],[gl.FRAGMENT_SHADER,fragment]]) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader,src);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader,gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(shader));
    gl.attachShader(program,shader);
    gl.deleteShader(shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program,gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(program));
  gl.useProgram(program);
  u = Object.fromEntries([...names,'rect','night','altitude','time'].map(k=>[k,gl.getUniformLocation(program,k)]));
  gl.enable(gl.SCISSOR_TEST);
  gl.disable(gl.DITHER);
  gl.clearColor(.17,.24,.38,1);
}
function palette(h) {
  const i = keys.findIndex(key=>key[0]>h);
  const [a,A,n,y] = keys[i-1], [b,B,m,z] = keys[i];
  const t = (h-a)/(b-a), f=t*t*(3-2*t);
  names.forEach((k,j)=>gl.uniform3fv(u[k],mix(A[j],B[j],f).map(encode)));
  gl.uniform1f(u.night,n+(m-n)*f);
  gl.uniform1f(u.altitude,y+(z-y)*f);
}
let monitors;
try {
  const list = JSON.parse(params.get('monitors'));
  if (Array.isArray(list)) monitors = list.filter(r=>r && [r.x,r.y,r.w,r.h].every(Number.isSafeInteger) && r.w>0 && r.h>0);
} catch { /* Invalid JSON falls back to a single viewport. */ }

let paused=false, lost=false, raf=null, last=null, elapsed=0, next=0;
function frame(now) {
  raf=requestAnimationFrame(frame);
  if (now+.001<next) return;
  next = now+interval;
  if (last!==null) elapsed+=(now-last)/1000;
  last=now;
  const w=Math.max(1,Math.round(innerWidth*devicePixelRatio));
  const h=Math.max(1,Math.round(innerHeight*devicePixelRatio));
  if (canvas.width!==w) canvas.width=w;
  if (canvas.height!==h) canvas.height=h;
  palette(hour());
  gl.uniform1f(u.time,elapsed);
  if (monitors?.length) {
    gl.scissor(0,0,w,h);
    gl.clear(gl.COLOR_BUFFER_BIT);
  }
  for (const r of monitors?.length ? monitors : [{x:0,y:0,w,h}]) {
    const bottom=h-r.y-r.h;
    gl.viewport(r.x,bottom,r.w,r.h);
    gl.scissor(r.x,bottom,r.w,r.h);
    gl.uniform4f(u.rect,r.x,bottom,r.w,r.h);
    gl.drawArrays(gl.TRIANGLES,0,3);
  }
}
function sync() {
  if (lost || paused || document.hidden) {
    if (raf!==null) cancelAnimationFrame(raf);
    raf=last=null;
    next=0;
  } else if (raf===null) raf=requestAnimationFrame(frame);
}
window.addEventListener('winknife:pause',()=>{paused=true; sync();});
window.addEventListener('winknife:resume',()=>{paused=false; sync();});
document.addEventListener('visibilitychange',sync);
canvas.addEventListener('webglcontextlost',e=>{e.preventDefault(); lost=true; sync();});
canvas.addEventListener('webglcontextrestored',()=>{init(); lost=false; sync();});
init();
sync();
})();
