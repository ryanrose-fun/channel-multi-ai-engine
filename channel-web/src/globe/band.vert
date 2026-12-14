attribute vec4 edge;attribute vec4 tint;
uniform float phase,amplitude;
varying vec4 color;
void main(){vec2 p=edge.xy;p.y+=amplitude*sin(phase-edge.z);
  gl_Position=screenPoint(p);color=tint;}
