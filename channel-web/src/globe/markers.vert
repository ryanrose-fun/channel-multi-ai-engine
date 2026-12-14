attribute vec4 node;attribute vec2 timing;uniform float clock;
attribute vec3 nextNode; varying float age,hidden;
void main(){float t=fract(clock+timing.x);age=max(0.,(t-.66)/.20);
  float progress=min(1.,t/.66)*80.;
  vec3 v=project(mix(node.xyz,nextNode,clamp(progress-node.w*80.,0.,1.)));hidden=max(v.z,length(v.xy)-1.);
  gl_Position=screenPoint(center+v.xy*radius);
  gl_PointSize=(max(9.,radius*.031)+age*radius*.05)*dpr;}
