attribute vec2 pos; varying vec2 uv;
void main(){uv=pos*1.12;gl_Position=screenPoint(center+radius*uv);}
