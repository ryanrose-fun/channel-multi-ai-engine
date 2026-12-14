attribute vec4 node;attribute vec2 timing;uniform float clock;
varying float opacity;varying float hidden;
void main(){vec3 v=project(node.xyz);
  float t=fract(clock+timing.x),head=min(1.,t/.66);
  opacity=sqrt(clamp(1.-(head-node.w)/.55,0.,1.))*step(node.w,head)*(1.-smoothstep(.66,.86,t));
  hidden=max(v.z,length(v.xy)-1.);
  gl_Position=screenPoint(center+radius*v.xy);
  gl_PointSize=max(4.,radius*.023)*dpr;
}
