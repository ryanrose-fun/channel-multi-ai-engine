varying float opacity,hidden;uniform float point;uniform vec3 flightColor;
void main(){if(hidden<0.)discard;
  float a=opacity;
  if(point>.5)a*=1.-smoothstep(.09,.5,length(gl_PointCoord-.5));
  gl_FragColor=vec4(flightColor,a);}
