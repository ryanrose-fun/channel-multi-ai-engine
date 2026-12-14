void main(){float a=1.-smoothstep(.23,.5,length(gl_PointCoord-.5));
  gl_FragColor=vec4(vec3(.98),a);}
