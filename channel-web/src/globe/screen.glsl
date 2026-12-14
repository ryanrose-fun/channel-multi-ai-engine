uniform vec2 viewport,center;
uniform float radius,dpr;
vec4 screenPoint(vec2 p){return vec4(p/viewport*vec2(2.,-2.)+vec2(-1.,1.),0.,1.);}
