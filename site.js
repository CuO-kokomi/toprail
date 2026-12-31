(() => {
 const $ = id => document.getElementById(id);
 const scenes = ['queue','open','next','gemini'];
 const notes = {
  zh: ['待回看 2 条。先点开 Codex。','依然有 2 条。看完再标记。','还剩 1 条：Gemini。','Gemini 的记录还在，随时能继续。'],
  en: ['2 to review. Open Codex first.','Still 2. Mark Codex when ready.','1 left: Gemini.','The Gemini report is still here.']
 };
 const labels = {
  zh: ['展开 Codex','标记处理','查看 Gemini','重新演示'],
  en: ['Open Codex','Mark reviewed','Check Gemini','Replay']
 };
 const desc = {
  zh:['Codex 和 Gemini 各有一条已完成记录。','Codex 报告展开，仍有两条待回看。','Codex 已标记处理，Gemini 还在队列中。','Gemini 的本地任务报告。'],
  en:['Completed entries for Codex and Gemini.','The Codex report is open. Both tasks remain in To review.','Only Gemini remains after marking Codex reviewed.','The local task report for Gemini.']
 };
 const base='https://github.com/CuO-kokomi/toprail';
 let lang, step=0;
 const en = () => lang==='en';
 const report = $('scene');
 const movie = $('video');
 const dialog = $('player');
 let preload=[];
 function show(n) {
   step=n;
   const nextLabel=labels[lang][step];
   $('stepnote').textContent=notes[lang][step];
   $('advance').querySelector('span').textContent=nextLabel;
   $('advance').querySelector('use').setAttribute('href', n===3?'#reset':'#arr');
   if(document.activeElement===$('hot') && n===3) $('advance').focus({preventScroll:true});
   $('hot').hidden=n===3;
   $('hot').setAttribute('aria-label',nextLabel);
   const [x,y,w,h]=n===1?(en()?[516,109,116,27.4]:[551,109,81,27.4]):[27,104,127,37];
   const panelH=[233,358,169,294][n];
   Object.assign($('hot').style,{left:x/662*100+'%',top:y/panelH*100+'%',width:w/662*100+'%',height:h/panelH*100+'%'});
   const path='media/'+scenes[n]+'-'+lang+'.png';
   report.alt=desc[lang][step];report.width=1324;report.height=panelH*2;
   report.classList.remove('pop');report.src=path;
   report.onload=()=>report.classList.add('pop');
   $('picture').style.borderRadius='3.4% / '+22/panelH*100+'%';
   document.querySelectorAll('[data-stage]').forEach(b=>b.setAttribute('aria-pressed', Number(b.dataset.stage)===Math.min(n,2)?'true':'false'));
 }
 function render() {
   lang=location.hash==='#en'?'en':location.hash==='#zh'?'zh':location.pathname.endsWith('/en.html')?'en':'zh';
   document.documentElement.lang=en()?'en':'zh-CN';
   document.title=en()?'Toprail · A desktop island for AI coding agents':'Toprail · 给 AI 编程助手的桌面灵动岛';
   $('lang').setAttribute('href',en()?(location.protocol==='file:'?'index.html':'./'):'en.html');
   $('lang').setAttribute('aria-label',en()?'切换到中文':'Switch to English');
   $('guide').href=base+'/blob/main/'+(en()?'README.md':'README.zh-CN.md');
   $('support').href=$('guide').href+(en()?'#supported-agents':'#八个智能体各自能做什么');
   document.querySelectorAll('[data-art]').forEach(el=>el.src='media/'+el.dataset.art+'-'+lang+'.png');
   document.querySelector('.long').alt=en()?'Codex, waiting for input. 5-hour and 7-day quota remaining.':'Codex · 待输入 · 5 小时与 7 天剩余额度';
   $('capsule').title=en()?'Collapse or expand the sample island':'切换演示胶囊';
   $('capsule').setAttribute('aria-label',$('capsule').title);
   $('approve').src='media/approve-'+(en()?'en':'zh-CN')+'.jpg';
   $('approve').alt=en()?'Claude Code asks to run npm test.':'Claude Code 请求运行 npm test';
   $('usage').alt=en()?'Demo data for quotas, estimated costs, and token speed.':'用量分析演示数据：额度、估算费用与 Token 速度';
   $('player').setAttribute('aria-label',en()?'Toprail 15-second demo':'Toprail 15 秒演示');
   $('close').setAttribute('aria-label',en()?'Close':'关闭');
   document.querySelector('.steps').setAttribute('aria-label',en()?'Task walkthrough':'任务演示');
   $('save').href='media/toprail-demo-'+lang+'.mp4';
   show(step);
   const nextLang=lang;
   const warm=()=>{
    if(nextLang!==lang || (navigator.connection && navigator.connection.saveData))return;
    preload=scenes.slice(1).map(scene=>{const img=new Image();img.fetchPriority='low';img.src='media/'+scene+'-'+nextLang+'.png';return img;});
   };
   if ('IntersectionObserver' in window) {
     const near=new IntersectionObserver(items=>{if(items[0].isIntersecting){near.disconnect();warm()}},{rootMargin:'120px'});
     near.observe($('tour'));
   } else warm();
 }
 function play(){
   const source='media/toprail-demo-'+lang+'.mp4';
   if(typeof dialog.showModal!=='function'||!movie.canPlayType('video/mp4')) {location.href=source;return;}
   movie.replaceChildren();movie.poster='media/cover-'+lang+'.jpg';movie.src=source;
   if(location.protocol!=='file:'){
     const track=document.createElement('track');
     track.kind='captions';track.label=en()?'English':'简体中文';track.srclang=en()?'en':'zh-CN';
     track.src=source.replace('.mp4','.vtt');movie.append(track);
   }
   dialog.showModal();movie.currentTime=0;movie.play().catch(()=>{});
 }
 $('lang').addEventListener('click',event=>{
   if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey || event.button!==0) return;
   event.preventDefault();
   if (location.protocol==='file:') { location.hash=en()?'zh':'en'; return; }
   history.pushState(null, '', $('lang').getAttribute('href'));render();
 });
 window.addEventListener('popstate',render);
 window.addEventListener('hashchange',render);
 $('watch').addEventListener('click',play);
 $('close').addEventListener('click',()=>dialog.close());
 dialog.addEventListener('close',()=>{movie.pause();movie.removeAttribute('src');movie.load();$('watch').focus({preventScroll:true});});
 dialog.addEventListener('click',e=>{if(e.target===dialog)dialog.close();});
 $('capsule').addEventListener('click',()=>{const el=$('capsule');el.setAttribute('aria-pressed',el.getAttribute('aria-pressed')==='true'?'false':'true');});
 document.querySelectorAll('[data-stage]').forEach(el=>el.addEventListener('click',()=>show(Number(el.dataset.stage))));
 for(const id of ['hot','advance'])$(id).addEventListener('click',()=>show((step+1)%4));
 render();
})();
