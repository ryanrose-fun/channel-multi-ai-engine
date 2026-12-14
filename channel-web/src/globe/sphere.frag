varying vec2 uv;uniform float radius;
void main(){
  float d=length(uv), dist=(d-1.)*radius;
  vec3 sea=mix(vec3(.115),vec3(.025),smoothstep(.05,.88,length(uv+vec2(.13,.21))));
  sea=mix(sea,vec3(.23),smoothstep(.88,1.,d));
  float rim=exp(-abs(dist)*1.05), halo=exp(-max(dist,0.)*.19);
  float alpha=dist<0.?1.:max(rim,halo*.52);
  vec3 tint=dist<0.?sea:vec3(.80);
  gl_FragColor=vec4(mix(tint,vec3(1.),rim),alpha);
}
