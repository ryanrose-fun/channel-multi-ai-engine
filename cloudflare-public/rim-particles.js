const host = document.querySelector('.rim .fibres');
const motion = matchMedia('(prefers-reduced-motion: reduce)');
if (host) startGrain(host).catch(console.warn);

async function startGrain(host) {
  const canvas = document.createElement('canvas');
  canvas.className = 'rim-grain';
  canvas.setAttribute('aria-hidden', 'true');
  const gl = canvas.getContext('webgl2', { alpha:false, antialias:false, depth:false });
  if (!gl) return;
  const program = gl.createProgram();
  function shader(type, source) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(shader));
    gl.attachShader(program, shader);
  }
  shader(gl.VERTEX_SHADER, `#version 300 es
    out vec2 uv;
    void main(){
      vec2 v=vec2((gl_VertexID<<1)&2, gl_VertexID&2);
      uv=vec2(v.x,1.-v.y);
      gl_Position=vec4(v*2.-1.,0.,1.);
    }`);
  shader(gl.FRAGMENT_SHADER, `#version 300 es
    precision highp float;
    in vec2 uv;
    out vec4 pixel;
    uniform sampler2D base, sweep;
    uniform float time, widthRatio;
    uniform vec3 pointer;
    uniform float backlight;
    const vec2 extent=vec2(1672.,941.), centre=vec2(836.,1090.);
    float silver(vec2 p,float light){
      vec2 q=(p+centre)/extent;
      return mix(texture(base,q).r,texture(sweep,q).r,light);
    }
    // Jitter each facet independently. Overlapping layers have different
    // spacing and orientation so the sampling cells never form visible rows.
    vec3 seed(vec2 cell){
      vec3 h=fract(cell.xyx*vec3(.1031,.1030,.0973));
      h+=dot(h,h.yxz+33.33);
      return fract((h.xxy+h.yzz)*h.zyx);
    }
    float pockets(vec2 p){
      vec2 i=floor(p), f=smoothstep(vec2(0.),vec2(1.),fract(p));
      return mix(mix(seed(i).z,seed(i+vec2(1,0)).z,f.x),
                 mix(seed(i+vec2(0,1)).z,seed(i+1.).z,f.x),f.y);
    }
    float facets(vec2 material,float spacing,float rotation,float salt){
      float c=cos(rotation),s=sin(rotation);
      vec2 q=mat2(c,s,-s,c)*material/spacing+salt;
      vec2 cell=floor(q),local=fract(q);
      float aa=clamp(.5*max(length(dFdx(q)),length(dFdy(q))),.035,.38);
      float value=0.;
      for(int y=-1;y<=1;y++)for(int x=-1;x<=1;x++){
        vec2 offset=vec2(x,y);
        // A fleck cannot reach this pixel from beyond its maximum softened radius.
        vec2 gap=max(abs(local-offset-.5)-.5,0.);
        if(dot(gap,gap)>(.295+aa)*(.295+aa)) continue;
        vec3 h=seed(cell+offset);
        vec2 delta=local-offset-h.xy;
        float r=.055+.24*h.z*h.z;
        float coverage=1.-smoothstep(max(0.,r-aa),r+aa,length(delta));
        value+=coverage*(.14+.86*h.z)*min(1.,r/aa);
      }
      return value;
    }
    void main(){
      vec2 p=(vec2((uv.x-.5)*widthRatio+.5,uv.y)*extent)-centre;
      float radius=length(p);
      // Beyond the grain, the remaining halo is below one display level.
      if(radius<576. || radius>900.){pixel=vec4(0.,0.,0.,1.);return;}
      float angle=atan(p.x,-p.y);
      float light=1.-smoothstep(.08,.7,abs(angle-.54*sin(time*.42)));
      float distanceFromRim=radius-676.;
      // A low silver glow peeks out just behind the upper-left silhouette.
      float edge=radius-700.;
      float sourceAngle=-.16+.56*sin(time*.19-.36);
      float backArc=exp(-pow(abs(angle-sourceAngle)/.30,2.));
      float halo=backlight*backArc*smoothstep(-3.,6.,edge)
                 *(.098*exp(-abs(edge)/17.)+.032*exp(-abs(edge)/44.));
      vec3 spill=halo*vec3(.89,.95,1.);
      if(abs(distanceFromRim)>100.){pixel=vec4(spill,1.);return;}
      vec2 material=vec2(angle*676.,distanceFromRim);
      vec2 offset=p-pointer.xy;
      float proximity=exp(-dot(offset,offset)/1800.)*pointer.z;
      vec2 tangent=vec2(-p.y,p.x)/radius;
      material-=vec2(dot(offset,tangent),dot(offset,p/radius))*proximity*.82;
      float width=24.+4.*sin(angle*3.1+.4);
      float band=exp(-.5*pow(distanceFromRim/width,2.));
      // Separate streams use rigid translations so flecks keep their shape
      // even after the page has been animating for a long time.
      float fine=facets(material-vec2(time*11.,0.),1.64,.41,71.);
      float mid=facets(material-vec2(time*16.,0.),3.08,-.78,139.);
      float sparse=facets(material-vec2(time*24.,0.),5.42,1.18,217.);
      float quiet=facets(material-vec2(time*3.5,0.),1.82,-.21,41.);
      float ambling=facets(material-vec2(time*10.,0.),5.12,.89,307.);
      float drift=pockets(vec2(material.x/104.,material.y/12.));
      fine=mix(fine,quiet,.18+.43*drift);
      sparse=mix(sparse,ambling,smoothstep(.18,.76,drift));
      float glow=silver(p,light);
      // Sample along the arc to recover the continuous fibre underneath the flecks.
      float strand=.30*glow+.20*(silver(p-2.7*tangent,light)+silver(p+2.7*tangent,light))
                    +.15*(silver(p-6.1*tangent,light)+silver(p+6.1*tangent,light));
      // Wrap a grazing light around the cross-section of the silver bundle.
      float winding=pockets(vec2(material.x/96.,material.y/27.));
      float flank=clamp((distanceFromRim+8.*(winding-.5))/38.,-.98,.98);
      vec3 normal=vec3(sin(angle)*flank,-cos(angle)*flank,sqrt(1.-flank*flank));
      float az=.58*sin(time*.42);
      vec3 lamp=normalize(vec3(sin(az),-cos(az),.46));
      float diffuse=max(0.,dot(normal,lamp));
      float reflection=pow(max(0.,dot(normal,normalize(lamp+vec3(0,0,1)))),18.);
      float depth=pockets(vec2((material.x-time*15.)/49.,material.y/13.));
      float envelope=pow(max(.03,cos(angle)),.65);
      float shade=(.18+.72*diffuse)*(.62+.64*winding);
      float under=band*fine*(.44+.60*depth)*shade;
      float body=band*mid*(.40+.62*strand+.48*diffuse)*(.32+.86*depth);
      float nearFacet=smoothstep(.42,.86,sparse);
      under*=.73+.21*depth;
      body*=.80+.16*depth;
      float front=sqrt(band)*sparse*(.64+.36*nearFacet)*(.40+.66*diffuse+1.85*reflection);
      float v=envelope*(under+body+front+band*mid*reflection*.85)
             +strand*(.12+.22*diffuse+.25*reflection)*(.58+.72*winding);
      if(pointer.z>0.){
        // Use the measured fibre profile as relief. Opposite faces respond
        // differently as the low point light crosses the same strand.
        vec2 radial=p/radius;
        vec3 key=normalize(vec3(-offset,38.-12.*depth));
        float slope=silver(p+radial*1.4,light)-silver(p-radial*1.4,light);
        vec3 face=normalize(normal-vec3(radial*slope*2.8,0.));
        float facing=max(0.,dot(face,key));
        float glint=pow(max(0.,dot(face,normalize(key+vec3(0,0,1)))),12.);
        float blocker=silver(p+key.xy*4.,light);
        float shelter=clamp((blocker-strand)*2.5,0.,1.);
        float reach=exp(-dot(offset,offset)/8900.);
        float shadow=clamp(.33*(1.-facing)+.46*shelter+.20*(1.-depth),0.,.8);
        v*=1.-reach*shadow;
        float exposed=(.28+.72*depth)*(1.-.75*shelter);
        v+=reach*exposed*(sqrt(band)*sparse*(.26*facing+nearFacet*(.94*facing+3.1*glint))
                   +band*mid*strand*(.55*facing+glint)+strand*.32*glint);
        v*=1.-.18*proximity;
      }
      v+=backlight*backArc*.26*exp(-abs(edge)/19.)*(strand+band*mid);
      pixel=vec4(vec3(v)+spill,1.);
    }`);
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(program));
  gl.useProgram(program);
  const maps = await Promise.all(['filament-native-4k.png','filament-softlight-4k.png'].map(async src=>{
    const img=new Image(); img.src=src; await img.decode(); return img;
  }));
  maps.forEach((img,i)=>{
    gl.activeTexture(gl.TEXTURE0+i);
    gl.bindTexture(gl.TEXTURE_2D,gl.createTexture());
    gl.texImage2D(gl.TEXTURE_2D,0,gl.RGB,gl.RGB,gl.UNSIGNED_BYTE,img);
    gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.LINEAR);
    gl.uniform1i(gl.getUniformLocation(program,i?'sweep':'base'),i);
  });
  const clock=gl.getUniformLocation(program,'time'), ratio=gl.getUniformLocation(program,'widthRatio');
  gl.uniform1f(gl.getUniformLocation(program,'backlight'),1);
  host.prepend(canvas);
  const hero=host.closest('.rim');
  const dot=document.createElement('span');
  dot.className='rim-pointer';
  dot.setAttribute('aria-hidden','true');
  hero.append(dot);
  const pointer=gl.getUniformLocation(program,'pointer');
  let px=0,py=0,hover=false;
  function leave(){
    hover=false;
    hero.classList.remove('rim-pointer-active');
  }
  hero.addEventListener('pointermove',event=>{
    if(event.pointerType!=='mouse'||canvas.hidden||motion.matches||
       event.target.closest('a,button,input,select,textarea')){leave();return;}
    const bounds=hero.getBoundingClientRect();
    px=event.clientX;py=event.clientY;hover=true;
    dot.style.transform='translate('+ (px-bounds.left)+'px,'+(py-bounds.top)+'px)';
    hero.classList.add('rim-pointer-active');
  });
  hero.addEventListener('pointerleave',leave);
  window.addEventListener('blur',leave);
  let visible=false, frame=0, time=0, last=0;
  function refresh(){
    cancelAnimationFrame(frame); last=0;
    const run=visible && !motion.matches && !document.hidden && !gl.isContextLost();
    host.classList.toggle('grain-ready',run);
    canvas.hidden=!run;
    if(!run) leave();
    if(run) frame=requestAnimationFrame(draw);
  }
  function draw(now){
    if(last) time+=Math.min(now-last,100)/1000;
    last=now;
    const w=host.clientWidth,h=host.clientHeight;
    const dpr=Math.min(2,devicePixelRatio,Math.sqrt(3200000/Math.max(1,w*h)));
    if(canvas.width!==Math.round(w*dpr)||canvas.height!==Math.round(h*dpr)){
      canvas.width=Math.round(w*dpr); canvas.height=Math.round(h*dpr);
      gl.viewport(0,0,canvas.width,canvas.height);
    }
    gl.uniform1f(ratio,matchMedia('(max-width:650px)').matches?w/h*941/1672:1);
    if(hover){
      const b=host.getBoundingClientRect();
      const sx=matchMedia('(max-width:650px)').matches?h/941:w/1672;
      gl.uniform3f(pointer,(px-b.left-w/2)/sx,(py-b.top)*941/h-1090,1);
    }else gl.uniform3f(pointer,0,0,0);
    gl.uniform1f(clock,time);
    gl.drawArrays(gl.TRIANGLES,0,3);
    frame=requestAnimationFrame(draw);
  }
  canvas.addEventListener('webglcontextlost', refresh);
  document.addEventListener('visibilitychange',refresh);
  motion.addEventListener('change',refresh);
  new IntersectionObserver(([entry])=>{visible=entry.isIntersecting;refresh();}).observe(host);
}
