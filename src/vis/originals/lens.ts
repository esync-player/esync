// A camera lens for eSync originals: depth of field from an inverse depth kept in alpha
// (alpha = min(1, 0.5 / distance)). down -> blur -> soft run at half size; comb mixes the
// sharp full-size picture with the blur by how far each pixel is from the focus.
// down: a half-size copy, averaged, keeping the nearest depth
export const DOWN = `uniform sampler2D tA;void main(){vec2 uv=gl_FragCoord.xy/uRes,o=.5/uRes;
 vec4 a=texture(tA,uv+vec2(-o.x,-o.y)),b=texture(tA,uv+vec2(o.x,-o.y)),c=texture(tA,uv+vec2(-o.x,o.y)),d=texture(tA,uv+o);
 O=vec4(min((a.rgb+b.rgb+c.rgb+d.rgb)*.25,vec3(2.5)),max(max(a.a,b.a),max(c.a,d.a)));}`;
// blur: gather a depth-of-field disc from the half-size copy (scatter-as-gather)
export const BLUR = `uniform sampler2D tH;uniform float uFz,uK,uR,uN;
float coc(float a){return min(uR,uK*abs(a*2.-uFz));}
void main(){vec2 uv=gl_FragCoord.xy/uRes,px=1./uRes;
 vec4 C=texture(tH,uv);float cc=coc(C.a),j0=hash(gl_FragCoord.xy)*6.2832;
 vec3 acc=C.rgb/max(cc*cc,1.);float ws=1./max(cc*cc,1.);
 for(float i=0.;i<64.;i++){if(i>=uN)break;float r=sqrt((i+.5)/uN)*uR,an=i*2.39996+j0;
  vec4 s=texture(tH,uv+vec2(cos(an),sin(an))*r*px);float cs=coc(s.a);
  // a sharper thing in front hides what is behind it
  if(s.a<C.a)cs=min(cs,cc);
  float w=clamp(cs-r+1.,0.,1.)/max(cs*cs,1.);acc+=s.rgb*w;ws+=w;}
 O=vec4(acc/ws,C.a);}`;
// soft: a small tent blur over the gathered picture, to melt the sampling pattern
export const SOFT = `uniform sampler2D tB;void main(){vec2 uv=gl_FragCoord.xy/uRes,o=1./uRes;vec4 c=texture(tB,uv)*.25;
 for(int i=0;i<4;i++){vec2 d=vec2(i<2?(i==0?1.:-1.):0.,i>=2?(i==2?1.:-1.):0.)*o*1.5;c+=texture(tB,uv+d)*.125;c+=texture(tB,uv+vec2(d.y,-d.x)+d)*.0625;}
 O=c;}`;
// comb: what is in focus stays sharp from the full-size picture; the rest comes from the blur
export const COMB = `uniform sampler2D tA,tB;uniform float uFz,uK;
void main(){vec2 uv=gl_FragCoord.xy/uRes;vec4 a=texture(tA,uv),b=texture(tB,uv);
 float cc=uK*abs(a.a*2.-uFz);O=vec4(mix(a.rgb,b.rgb,smoothstep(.6,2.2,cc)),1);}`;
