#version 300 es
out vec2 uv;
void main(){
  vec2 v=vec2((gl_VertexID<<1)&2, gl_VertexID&2);
  uv=vec2(v.x,1.-v.y);
  gl_Position=vec4(v*2.-1.,0.,1.);
}
