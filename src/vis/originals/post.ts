// Shared finishing pass for eSync's own visualizers: bloom from the HDR scene buffer,
// chromatic fringe (desktop only), vignette, ACES tone map, gamma. It also upscales the
// scene buffer to the screen, which is how the phone tier's 0.7x drawing reaches the panel.
export const POST_FS = `
uniform sampler2D tScn;
uniform float uBloom, uCA, uThresh;
vec3 aces(vec3 x){return clamp((x*(2.51*x+.03))/(x*(2.43*x+.59)+.14),0.,1.);}
void main(){
 vec2 uv=gl_FragCoord.xy/uRes,d=uv-.5;
 vec3 c;
 if(uCA>0.){float k=uCA*dot(d,d)*4.;c=vec3(texture(tScn,uv-d*k).r,texture(tScn,uv).g,texture(tScn,uv+d*k).b);}
 else c=texture(tScn,uv).rgb;
 vec3 b=vec3(0);float n=uTier>.5?8.:24.;
 for(float i=0.;i<24.;i++){if(i>=n)break;float a=i*2.39996,r=sqrt((i+.5)/n);
  vec2 o=vec2(cos(a),sin(a))*vec2(uRes.y/uRes.x,1);
  b+=max(texture(tScn,uv+o*r*.025).rgb-uThresh,0.)+max(texture(tScn,uv+o*r*.08).rgb-uThresh,0.)*.6;}
 c+=b/n*uBloom;
 c*=1.-.45*dot(d*vec2(uRes.x/uRes.y,1)/max(uRes.x/uRes.y,1.),d*vec2(uRes.x/uRes.y,1)/max(uRes.x/uRes.y,1.))*2.;
 O=vec4(pow(aces(c),vec3(1./2.2)),1);
}`;
