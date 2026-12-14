uniform vec4 rotation;
vec3 project(vec3 v){
  float d=v.z*rotation.y-v.x*rotation.x;
  return vec3(v.x*rotation.y+v.z*rotation.x,
    -(v.y*rotation.w-d*rotation.z),d*rotation.w+v.y*rotation.z);
}
