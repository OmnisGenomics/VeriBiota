"""Offline Chromium checks for VERIBIOTA-060. Set CHROME_BIN to override.
Use --playwright and Python Playwright for browser builds without --dump-dom.
"""
from pathlib import Path
import os,shutil,subprocess,tempfile,sys

test = r"""<script>
(function(){
const check=(ok,msg)=>{if(!ok)throw new Error(msg)};
const change=(id,v)=>{if($(id).value===String(v))return;$(id).value=v;$(id).dispatchEvent(new Event("change"))};
const rows=id=>$(id).rows.length;
const content=(id,i,j)=>$(id).rows[i].cells[j].textContent;
const q=(x,h,d=3)=>Number(x.toFixed(d))===h&&x!==h?(x<h?'<':'>')+h+'%':x.toFixed(d)+'%';
const pp=x=>x==null?'—':(x>=.0005?'+':'')+(Math.abs(x)<.0005?0:x).toFixed(3);
const commas=x=>Number(x).toLocaleString('en-US');
const widths=()=>check(document.documentElement.scrollWidth<=innerWidth+1,'page width');
check(D.cells.length===896&&D.panels.length===32&&D.shapes.length===28,"primary data");
check(D.byjob.length===2240&&D.positions.length===96,"sensitivity data");
const misses=D.cells.filter(r=>r.mode==='Wide'&&!r.passed);
check(rows('cpuGroups')===4&&rows('score')===4&&rows('failed')===misses.length,"primary rows");
check($('headline').textContent.includes((112-misses.length)+' of 112'),'pass count');
check($('missbox').hidden===(misses.length===0),'misses visibility');
check($('links').querySelectorAll('a').length===7,'source links');
for(const name of ['valid','rejected','bitwise'])check($('audit').textContent.includes(commas(D.totals[name])),'audit totals');
const panels=['Linux A','Linux B','Windows A','Windows B'];
for(const [i,p] of panels.entries()){
 const v=D.panels.find(r=>r.panel===p&&r.mode==='Wide');
 for(const [k,size] of ['small','midsize','large'].entries())check(content('cpuGroups',i,k+1)===Number(D.cpu_groups.find(r=>r.panel===p&&r.group===size).saving_pct).toFixed(2)+'%','CPU by size');
 check(content('score',i,0)===p&&content('score',i,1)===v.passed+'/28'&&content('score',i,2)===q(v.median,5)&&content('score',i,3)===q(v.p95,10)&&content('score',i,4)===q(v.saving,22,2)&&content('score',i,5)===v.jobs+'/10','panel metrics');
}
check(D.primary==='Wide'&&$('mode').value==='Wide'&&$('measure').value==='p95','primary selection');
check(D.blocks.length===8&&D.focus.length===32&&D.contrasts.length===24,'diagnostic rows');
check(D.audits.length===24&&rows('verified')===6&&rows('policies')===8,'policy tables');
for(const k of ['targets','refs','block_calls','rejected','exact'])check($('diagAudit').textContent.includes(commas(D.diagTotals[k])),'diagnostic totals');
check($('builds').textContent.includes(String(D.tests??125))&&$('builds').textContent.includes(String(D.diagTests??127)),'tests');
const source='https://github.com/OmnisGenomics/VeriBiota/';
const urls=['commit/'+D.commit,...D.runs.map(x=>'actions/runs/'+x),'commit/'+D.diagPin,'actions/runs/'+D.diagRun,'commit/'+D.isoPin,'actions/runs/'+D.isoRun];
check([...document.querySelectorAll('#links a')].every((a,i)=>a.href===source+urls[i]&&!a.href.includes('undefined')),'source URLs');
check([...document.querySelectorAll('nav a')].every(a=>document.querySelector(a.hash)),'section links');
const sum=(list,k)=>list.reduce((n,a)=>n+Number(a[k]),0);
for(const [i,m] of ['Wide','Both','Early','Pause','Spin','Immediate','Duplicate','Solver'].entries()){
 const a=D.panels.filter(r=>r.mode===m);
 check(content('policies',i,0)===m&&content('policies',i,1)===sum(a,'passed')+'/112'&&content('policies',i,5)===sum(a,'cpu_pass')+'/4','policy result');
 if(i<6)for(const [j,k] of ['valid','rejected','bitwise'].entries()){
  const v=sum(D.audits.filter(r=>r.mode===m),k);
  check(content('verified',i,j+1)===commas(v),'policy audit');
 }
}
for(const b of document.querySelectorAll('[data-mode]')){
 b.click();
 check($('mode').value===b.dataset.mode&&$('measure').value==='p95','policy navigation');
}
$('show23').click();
check($('id').value==='23'&&$('mode').value==='Wide','diagnostic to grid');
$('diagnosticLink').click();
check(document.activeElement===$('controls'),'grid to diagnostic');
check(rows('blockCounts')===8&&$('cpuChart').querySelectorAll('.bar').length===12,'CPU layout');
for(const [i,p] of panels.entries()){
 const chart=$('cpuChart').children[i],wide=D.blocks.find(r=>r.panel===p&&r.mode==='Wide');
 const pri=D.panels.find(r=>r.panel===p&&r.mode==='Wide');
 for(const [j,v] of [pri.saving,wide.inner_save,wide.outer_save].entries()){
  const bar=chart.querySelectorAll('.bar')[j];
  check(bar.textContent===q(v,22,2)&&bar.dataset.name===['Primary','Individual','Blocks'][j],'CPU bar');
 }
 for(const [j,m] of ['Immediate','Wide'].entries()){
  const r=D.blocks.find(a=>a.panel===p&&a.mode===m);
  check(r.calls===13440&&r.blocks===280&&r.outer_ns>=r.inner_ns,'counter counts');
  const tab=[p,m,(r.inner_ns/1e9).toFixed(3)+' s',(r.outer_ns/1e9).toFixed(3)+' s',commas(r.inner_zero)+' / '+commas(r.calls),commas(r.outer_zero)+' / '+commas(r.blocks)];
  check(tab.every((cell,n)=>content('blockCounts',2*i+j,n)===cell),'counter table');
 }
 const grp=D.cpu_groups.find(r=>r.group==='all'&&r.panel===p);
 check(content('cpuGroups',i,4)===(100*grp.wide_zero/grp.calls).toFixed(2)+'%','zero counters');
}
widths();
for(const button of document.querySelectorAll('[data-fail]')){
 button.click();check($('id').value===button.dataset.fail&&$('mode').value==='Wide','miss navigation');
}
let cellsSeen=0,barsSeen=0,comparisons=0;
for(const m of ['Both','Pause','Early','Wide','Spin','Immediate','Duplicate','Solver']){
 change('mode',m);
 for(const k of ['p95','median']){
  change('measure',k);
  const buttons=[...document.querySelectorAll('[data-i]')];
  check(buttons.length===112,'workload grid');
  const expected=new Map(D.cells.filter(r=>r.mode===m).map(r=>[r.panel+' '+r.case,r]));
  for(const button of buttons){
   const v=expected.get(panels[+button.dataset.panel]+' '+button.dataset.i)[k],h=k==='median'?5:10;
   check(button.textContent===q(v,h,2).replace('%','')&&button.classList.contains('over')===(v>=h)&&button.classList.contains('near')===(v>=h*.9&&v<h),'workload cell');
   cellsSeen++;
  }
  buttons[0].click();
  check($('id').value==='0'&&document.querySelectorAll('.pick').length===4,'grid navigation');
  for(const id of (m==='Wide'&&k==='p95'?Array.from({length:28},(_,i)=>i):[0,8,23,24,27])){
   change('id',id);
   check(rows('detail')===4,'primary detail');
   check($('shapedetail').textContent.includes(commas(D.shapes.find(r=>r.case===id).values)+' values'),'shape');
   check(rows('omit')===Number(m==='Both'||m==='Wide')*4,'omission view');
   const positions=D.positions.filter(r=>r.case===id&&r.mode===m);
   check($('pairs').querySelectorAll('tbody tr').length===(positions.length?4:0),'pairs');
   for(const [index,p] of panels.entries()){
    const v=expected.get(p+' '+id);
    check(content('detail',index,2)===q(v.p95,10,4)&&content('detail',index,4)===String(v.production),'workload detail');
    if(m==='Wide'){
      const d=D.solver_sensitivity.find(r=>+r.case===id&&r.panel===p);
      const top=D.byjob.filter(r=>r.case===id&&r.panel===p&&r.mode==='Wide').sort((a,b)=>b.late-a.late||a.job-b.job).slice(0,3);
      check(content('references',index,1)===q(v.p95,10)&&content('references',index,3)===q(+d.mean_ref_p95,10),'reference sensitivity');
      check(content('references',index,6)===sum(top,'late')+' / '+v.late,'top three');
    }
    check($('referenceBox').hidden===(m!=='Wide'),'reference visibility');
    if(['Both','Wide'].includes(m)){
      const jobs=D.byjob.filter(r=>r.case===id&&r.panel===p&&r.mode===m);
      const top=jobs.sort((x,y)=>y.late-x.late||x.job-y.job)[0];
      check(jobs.length===10&&content('omit',index,1)===String(top.job)&&content('omit',index,5)===q(top.omit_p95,10),'omission data');
    }
   }
   check($('diagnosticLink').hidden===(id!==23),'diagnostic link visibility');
  }
 }
}
const names=['Wide','Fused','Delay','Combined'];
for(const s of ['23','Transfer']){
 change('scenario',s);
 const data=D.focus.filter(r=>String(r.scenario)===s);
 check(rows('pooled')===8,'pooled estimates');
 for(let i=0;i<8;i++){
   const os=i<4?'Linux':'Windows',arm=names[i%4];
   const pair=data.filter(r=>r.panel.startsWith(os)&&r.arm===arm);
   check(content('pooled',i,2)===commas(sum(pair,'late'))+' / '+commas(sum(pair,'n')),'both suites');
 }
 check(data.length===16&&data.every(r=>r.n===2560),'focus sample size');
 for(const k of ['p95','median','late','production','worker','handoff','late_both','worker_us']){
  change('metric',k);
  const visual=[...document.querySelectorAll('#focusChart .bar')];
  check(visual.length===16,'focus layout');
  for(const [i,b] of visual.entries()){
   const p=panels[i>>2],m=names[i%4];
   const r=data.find(r=>r.panel===p&&r.arm===m);
   const txt=k==='worker_us'?r.worker_us.toFixed(2)+' µs':k==='median'?q(r.median,5,2):k==='p95'?q(r.p95,10,2):(100*r[k]/r.n).toFixed(2)+'%';
   check(b.dataset.name===m&&b.textContent===txt&&b.getAttribute('aria-label').startsWith(p+', '+m+','),'focus bar '+p+' '+s+' '+m+' '+k);
   barsSeen++;
  }
  widths();
 }
 for(const p of panels){
  change('focusPanel',p);
  check(rows('stages')===4&&rows('changes')===3&&$('compTitle').textContent.includes(p),'focus tables');
  for(const [i,m] of names.entries()){
   const r=data.find(a=>a.panel===p&&a.arm===m);
   check([m,q(r.median,5),q(r.p95,10),r.worker_us.toFixed(2)+' µs',r.late+' / '+commas(r.n),r.production,r.worker,r.handoff,r.late_both].every((v,j)=>content('stages',i,j)===String(v)),'focus table values');
   if(i===0)continue;
   const c=D.contrasts.find(a=>a.panel===p&&a.arm===m&&String(a.scenario)===s);
   check([m,pp(c.delta),pp(c.low)+' to '+pp(c.high),pp(c.p95_delta),c.job_wins+' / 5'].every((v,j)=>content('changes',i-1,j)===v),'contrast values');
   comparisons++;
  }
 }
}
check(D.isolated.length===4&&rows('isolateTime')===4&&rows('isolateWork')===4,'completed-history layout');
check($('builds').textContent.includes('All eight builds'),'eight builds');
for(const [i,os] of ['Linux','Windows'].entries())for(const [j,s] of ['23','Transfer'].entries()){
 const r=D.isolated.find(v=>v.os===os&&String(v.scenario)===s);
 check(r.n===1024&&r.blocks===512&&r.wins>=0&&r.wins<=r.blocks,'control counts');
 const name=os+' · '+(s==='23'?'ID 23':'Transfer'),t=v=>v.toFixed(2)+' µs',pc=v=>v.toFixed(2)+'%';
 const time=[name,t(r.wide_us),t(r.fused_us),pc(r.reduction),t(r.wide_p95_us),t(r.fused_p95_us),r.wins+' / 512'];
 const work=[name,pc(r.paired),i?'Thread cycles':'Thread CPU time',pc(r.work_reduction)];
 check(time.every((v,k)=>content('isolateTime',2*i+j,k)===v),'completed history times');
 check(work.every((v,k)=>content('isolateWork',2*i+j,k)===v),'completed history work');
}
check(cellsSeen===1792&&barsSeen===256&&comparisons===24,'coverage');
for(const d of document.querySelectorAll('details:not([hidden])'))d.open=true;
widths();
check(!document.body.innerText.match(/\b(NaN|undefined|Infinity)\b/),'invalid display value');
document.documentElement.setAttribute('data-verified','yes');
})();
</script>"""

def run():
    chrome=os.environ.get("CHROME_BIN") or shutil.which("google-chrome") or shutil.which("chromium")
    if not chrome:raise RuntimeError('Set CHROME_BIN to a Chromium-compatible browser')
    page=Path(__file__).with_name('VERIBIOTA-060.html').read_text(encoding='utf8')
    args=['--disable-gpu','--disable-background-networking','--no-first-run']
    with tempfile.TemporaryDirectory() as d:
        f=Path(d)/'test.html'
        f.write_text(page.replace('</html>',test+'</html>'),encoding='utf8')
        for width in (390,1380):
            if '--playwright' in sys.argv:
                from playwright.sync_api import sync_playwright
                with sync_playwright() as p:
                    b=p.chromium.launch(executable_path=chrome,args=args)
                    tab=b.new_page(offline=True,viewport={'width':width,'height':960})
                    errors=[]
                    tab.on('pageerror',lambda e:errors.append(str(e)))
                    tab.goto(f.resolve().as_uri(),timeout=75000)
                    assert not errors and tab.locator('html').get_attribute('data-verified')=='yes',errors
                    b.close()
            else:
                command=[chrome,'--headless','--no-sandbox',*args,'--user-data-dir='+d+'/profile'+str(width),
                         '--window-size='+str(width)+',960','--dump-dom',f.resolve().as_uri()]
                r=subprocess.run(command,capture_output=True,timeout=75)
                assert r.returncode==0 and b'data-verified="yes"' in r.stdout[:2000],(r.stdout[:200],r.stderr[-1400:])
            print('Browser passed at width',width,'including 1,792 grid values, 12 CPU bars, 256 workload diagnostic bars, 24 contrasts and 4 completed-history rows.')

if __name__=='__main__':
    if not __debug__:raise RuntimeError("Enable assertions")
    run()
