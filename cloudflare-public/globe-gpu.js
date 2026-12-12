/* Static meshes stay on the graphics device. Animation updates only uniforms. */
function createGlobeRenderer(canvas, points, routes) {
  const gl=canvas.getContext('webgl',{alpha:true,antialias:true,depth:false,premultipliedAlpha:true});
  if(!gl)return null;
  const screen=`
    uniform vec2 viewport,center;
    uniform float radius,dpr;
    vec4 screenPoint(vec2 p){return vec4(p/viewport*vec2(2.,-2.)+vec2(-1.,1.),0.,1.);}
  `;
  const rotate=`
    uniform vec4 rotation;
    vec3 project(vec3 v){
      float d=v.z*rotation.y-v.x*rotation.x;
      return vec3(v.x*rotation.y+v.z*rotation.x,
        -(v.y*rotation.w-d*rotation.z),d*rotation.w+v.y*rotation.z);
    }
  `;
  function program(vertex,fragment){
    const p=gl.createProgram();
    for(const [type,source] of [[gl.VERTEX_SHADER,vertex],[gl.FRAGMENT_SHADER,fragment]]){
      const shader=gl.createShader(type);gl.shaderSource(shader,'precision highp float;\n'+source);
      gl.compileShader(shader);
      if(!gl.getShaderParameter(shader,gl.COMPILE_STATUS))throw Error(gl.getShaderInfoLog(shader));
      gl.attachShader(p,shader);gl.deleteShader(shader);
    }
    gl.linkProgram(p);
    if(!gl.getProgramParameter(p,gl.LINK_STATUS))throw Error(gl.getProgramInfoLog(p));
    const uniforms={};
    for(let i=0;i<gl.getProgramParameter(p,gl.ACTIVE_UNIFORMS);i++){
      const name=gl.getActiveUniform(p,i).name;uniforms[name]=gl.getUniformLocation(p,name);
    }
    const attributes={};
    for(let i=0;i<gl.getProgramParameter(p,gl.ACTIVE_ATTRIBUTES);i++){
      const name=gl.getActiveAttrib(p,i).name;attributes[name]=gl.getAttribLocation(p,name);
    }
    return {p,u:uniforms,attributes};
  }
  function mesh(data){
    const b=gl.createBuffer();gl.bindBuffer(gl.ARRAY_BUFFER,b);
    gl.bufferData(gl.ARRAY_BUFFER,new Float32Array(data),gl.STATIC_DRAW);return b;
  }
  const sphere=program(screen+`
    attribute vec2 pos; varying vec2 uv;
    void main(){uv=pos*1.12;gl_Position=screenPoint(center+radius*uv);}`,`
    varying vec2 uv;uniform float radius;
    void main(){
      float d=length(uv), dist=(d-1.)*radius;
      vec3 sea=mix(vec3(.115),vec3(.025),smoothstep(.05,.88,length(uv+vec2(.13,.21))));
      sea=mix(sea,vec3(.23),smoothstep(.88,1.,d));
      float rim=exp(-abs(dist)*1.05), halo=exp(-max(dist,0.)*.19);
      float alpha=dist<0.?1.:max(rim,halo*.52);
      vec3 tint=dist<0.?sea:vec3(.80);
      gl_FragColor=vec4(mix(tint,vec3(1.),rim),alpha);
    }`);
  const dots=program(screen+rotate+`
    attribute vec3 pos;
    void main(){vec3 v=project(pos);gl_Position=v.z>0.?screenPoint(center+v.xy*radius):vec4(2.,2.,0.,1.);
      gl_PointSize=max(1.,radius*.0058*dpr)+1.;}`,`
    void main(){float a=1.-smoothstep(.23,.5,length(gl_PointCoord-.5));
      gl_FragColor=vec4(vec3(.98),a);}`);
  const band=program(screen+`
    attribute vec4 edge;attribute vec4 tint;
    uniform float phase,amplitude;
    varying vec4 color;
    void main(){vec2 p=edge.xy;p.y+=amplitude*sin(phase-edge.z);
      gl_Position=screenPoint(p);color=tint;}`,`
    varying vec4 color;void main(){gl_FragColor=color;}`);
  const path=program(screen+rotate+`
    attribute vec4 node;attribute vec2 timing;uniform float clock;
    varying float opacity;varying float hidden;
    void main(){vec3 v=project(node.xyz);
      float t=fract(clock+timing.x),head=min(1.,t/.66);
      opacity=sqrt(clamp(1.-(head-node.w)/.55,0.,1.))*step(node.w,head)*(1.-smoothstep(.66,.86,t));
      hidden=max(v.z,length(v.xy)-1.);
      gl_Position=screenPoint(center+radius*v.xy);
      gl_PointSize=max(4.,radius*.023)*dpr;
    }`,`varying float opacity,hidden;uniform float point;uniform vec3 flightColor;
    void main(){if(hidden<0.)discard;
      float a=opacity;
      if(point>.5)a*=1.-smoothstep(.09,.5,length(gl_PointCoord-.5));
      gl_FragColor=vec4(flightColor,a);}`);
  const quad=mesh([-1,-1,1,-1,-1,1,1,1]), land=mesh(points);
  const samples=[];
  routes.forEach((route,i)=>route.forEach((p,j)=>samples.push(...p,j/(route.length-1),i*.382,0,...route[Math.min(j+1,route.length-1)])));
  const routeBuffer=mesh(samples);
  const markers=program(screen+rotate+`
    attribute vec4 node;attribute vec2 timing;uniform float clock;
    attribute vec3 nextNode; varying float age,hidden;
    void main(){float t=fract(clock+timing.x);age=max(0.,(t-.66)/.20);
      float progress=min(1.,t/.66)*80.;
      vec3 v=project(mix(node.xyz,nextNode,clamp(progress-node.w*80.,0.,1.)));hidden=max(v.z,length(v.xy)-1.);
      gl_Position=screenPoint(center+v.xy*radius);
      gl_PointSize=(max(9.,radius*.031)+age*radius*.05)*dpr;}`,`
    varying float age,hidden;uniform vec3 flightColor;
    void main(){if(age>=1.||hidden<0.)discard;
      float d=length(gl_PointCoord-.5);
      float a=max(1.-smoothstep(.22,.5,d),age>0.?exp(-abs(d-.42)*46.)*age:0.);
      gl_FragColor=vec4(mix(flightColor,vec3(1.),.65*(1.-smoothstep(.02,.12,d))),a*(1.-age));}`);
  let front,back,previousTracks;
  function ribbonMesh(tracks,section,r){
    const vertices=[],indices=[],colors=[[.008,.937,.945],[.259,.961,.094],[1,.792,.035],[1,.141,.275]];
    tracks.lanes.forEach((lane,index)=>{
      const upper=lane.upper[section],lower=lane.lower[section], phases=tracks.phases[section];
      // Cross-sections share the exact same vertices at the turnaround.
      const rows=upper.map((a,i)=>{
        const b=lower[i], dx=b[0]-a[0],dy=b[1]-a[1],width=Math.max(.01,Math.hypot(dx,dy));
        const nx=dx/width,ny=dy/width,glow=r*.063;
        const strength=section?Math.max(.16,1-i/(upper.length-1)):1;
        const color=colors[index],highlight=color.map(v=>v+(1-v)*.48);
        const row=[];
        function add(x,y,c,alpha){row.push([x,y,phases[i],0,...c,alpha*strength])}
        for(const [offset,alpha] of [[1,0],[.68,.035],[.39,.12],[.16,.26],[0,.48]])
          add(a[0]-nx*glow*offset,a[1]-ny*glow*offset,color,alpha);
        add(a[0],a[1],highlight,1);
        add(a[0]+nx*.95,a[1]+ny*.95,color,1);add(b[0],b[1],color,1);
        for(const [offset,alpha] of [[0,.46],[.16,.26],[.39,.12],[.68,.035],[1,0]])
          add(b[0]+nx*glow*offset,b[1]+ny*glow*offset,color,alpha);
        return row;
      });
      const first=vertices.length/8, columns=rows[0].length;
      for(const row of rows)for(const vertex of row)vertices.push(...vertex);
      for(let i=1;i<rows.length;i++)for(let j=1;j<columns;j++){
        const a=first+(i-1)*columns+j-1, b=a+columns;
        indices.push(a,b,a+1,a+1,b,b+1);
      }
    });
    const indexBuffer=gl.createBuffer();
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER,indexBuffer);
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER,new Uint16Array(indices),gl.STATIC_DRAW);
    return {buffer:mesh(vertices),indexBuffer,count:indices.length};
  }
  const enabled=new Set();
  function attribute(p,name,size,stride,offset){
    const a=p.attributes[name];
    if(a===undefined)return;
    gl.enableVertexAttribArray(a);enabled.add(a);
    gl.vertexAttribPointer(a,size,gl.FLOAT,false,stride,offset);
  }
  gl.enable(gl.BLEND);gl.blendFuncSeparate(gl.SRC_ALPHA,gl.ONE_MINUS_SRC_ALPHA,gl.ONE,gl.ONE_MINUS_SRC_ALPHA);
  return function render({w,h,cx,cy,r,dpr,yaw,pitch,tracks,phase,amplitude,time,flights,connections}){
    if(tracks!==previousTracks){
      if(front){gl.deleteBuffer(front.buffer);gl.deleteBuffer(back.buffer);gl.deleteBuffer(front.indexBuffer);gl.deleteBuffer(back.indexBuffer)}
      front=ribbonMesh(tracks,0,r);back=ribbonMesh(tracks,1,r);previousTracks=tracks;
    }
    gl.viewport(0,0,canvas.width,canvas.height);gl.clear(gl.COLOR_BUFFER_BIT);
    function use(p,buffer){
      for(const a of enabled)gl.disableVertexAttribArray(a);enabled.clear();
      gl.useProgram(p.p);gl.bindBuffer(gl.ARRAY_BUFFER,buffer);
      gl.uniform2f(p.u.viewport,w,h);
      if(p.u.center)gl.uniform2f(p.u.center,cx,cy);
      if(p.u.radius)gl.uniform1f(p.u.radius,r);
      if(p.u.dpr)gl.uniform1f(p.u.dpr,dpr);
      if(p.u.rotation)gl.uniform4f(p.u.rotation,Math.sin(yaw),Math.cos(yaw),Math.sin(pitch),Math.cos(pitch));
    }
    function ribbon(m){
      use(band,m.buffer);attribute(band,'edge',4,32,0);attribute(band,'tint',4,32,16);
      gl.uniform1f(band.u.phase,phase);gl.uniform1f(band.u.amplitude,amplitude);gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER,m.indexBuffer);gl.drawElements(gl.TRIANGLES,m.count,gl.UNSIGNED_SHORT,0);
    }
    ribbon(back);
    use(sphere,quad);attribute(sphere,'pos',2,0,0);gl.drawArrays(gl.TRIANGLE_STRIP,0,4);
    use(dots,land);attribute(dots,'pos',3,0,0);gl.drawArrays(gl.POINTS,0,points.length/3);
    if(connections){
      for(const p of [path,markers]){
        use(p,routeBuffer);attribute(p,'node',4,36,0);attribute(p,'timing',2,36,16);attribute(p,'nextNode',3,36,24);
        gl.uniform1f(p.u.clock,time/4800%1);
        routes.forEach((route,i)=>{
          gl.uniform3fv(p.u.flightColor,flights[i].color.rgb);
          if(p===path)gl.drawArrays(gl.LINE_STRIP,i*81,81);
          else {
            const t=(time/4800+i*.382)%1;
            if(t<.86)gl.drawArrays(gl.POINTS,i*81+Math.min(80,Math.floor(t/.66*80)),1);
          }
        });
      }
    }
    ribbon(front);
  };
}
