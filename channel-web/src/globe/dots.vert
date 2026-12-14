attribute vec3 pos;
void main(){vec3 v=project(pos);gl_Position=v.z>0.?screenPoint(center+v.xy*radius):vec4(2.,2.,0.,1.);
  gl_PointSize=max(1.,radius*.0058*dpr)+1.;}
