varying float age,hidden;uniform vec3 flightColor;
void main(){if(age>=1.||hidden<0.)discard;
  float d=length(gl_PointCoord-.5);
  float a=max(1.-smoothstep(.22,.5,d),age>0.?exp(-abs(d-.42)*46.)*age:0.);
  gl_FragColor=vec4(mix(flightColor,vec3(1.),.65*(1.-smoothstep(.02,.12,d))),a*(1.-age));}
