"""Offline Chromium checks for VERIBIOTA-059. Set CHROME_BIN to override.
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
check(D.diagnostic.length===480&&D.paired.length===540&&D.placement.length===240&&D.crossover.length===40,"diagnostic data");
check(D.byjob.length===2240&&D.positions.length===96,"sensitivity data");
const misses=D.cells.filter(r=>r.mode==='Both'&&!r.passed);
check(rows('cpuGroups')===4&&rows('score')===4&&rows('failed')===misses.length,"primary rows");
check($('headline').textContent.includes((112-misses.length)+' of 112'),'pass count');
check($('missbox').hidden===(misses.length===0),'misses visibility');
check($('links').querySelectorAll('a').length===5,'source links');
for(const name of ['valid','rejected','bitwise'])check($('audit').textContent.includes(commas(D.totals[name])),'audit totals');
const panels=['Linux A','Linux B','Windows A','Windows B'];
for(const [i,p] of panels.entries()){
 const v=D.panels.find(r=>r.panel===p&&r.mode==='Both');
 for(const [k,size] of ['small','midsize','large'].entries())check(content('cpuGroups',i,k+1)===Number(D.cpu_groups.find(r=>r.panel===p&&r.group===size).saving_pct).toFixed(2)+'%','CPU by size');
 check(content('score',i,0)===p&&content('score',i,1)===v.passed+'/28'&&content('score',i,2)===q(v.median,5)&&content('score',i,3)===q(v.p95,10)&&content('score',i,4)===q(v.saving,22,2)&&content('score',i,5)===v.jobs+'/10','panel metrics');
}
widths();
for(const button of document.querySelectorAll('[data-fail]')){
 button.click();check($('id').value===button.dataset.fail&&$('mode').value==='Both','miss navigation');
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
  for(const id of (m==='Both'&&k==='p95'?Array.from({length:28},(_,i)=>i):[0,8,23,24,27])){
   change('id',id);
   check(rows('detail')===4,'primary detail');
   check($('shapedetail').textContent.includes(commas(D.shapes.find(r=>r.case===id).values)+' values'),'shape');
   check(rows('omit')===Number(m==='Both'||m==='Pause')*4,'omission view');
   const positions=D.positions.filter(r=>r.case===id&&r.mode===m);
   check($('pairs').querySelectorAll('tbody tr').length===(positions.length?4:0),'pairs');
   for(const [index,p] of panels.entries()){
    const v=expected.get(p+' '+id);
    check(content('detail',index,2)===q(v.p95,10,4)&&content('detail',index,4)===String(v.production),'workload detail');
    if(['Both','Pause'].includes(m)){
      const jobs=D.byjob.filter(r=>r.case===id&&r.panel===p&&r.mode===m);
      const top=jobs.sort((x,y)=>y.late-x.late||x.job-y.job)[0];
      check(jobs.length===10&&content('omit',index,1)===String(top.job)&&content('omit',index,5)===q(top.omit_p95,10),'omission data');
    }
   }
   check($('diagnosticLink').hidden===![8,23,24,27].includes(id),'diagnostic link visibility');
  }
 }
}
$('diagnosticLink').click();check($('work').value==='27','diagnostic link destination');
function contrastMatches(id,i,r){
 const s=r.low==null?'—':pp(r.low)+' to '+pp(r.high);
 const cycles=(r.worker_cycles_delta>0?'+':'')+commas(r.worker_cycles_delta);
 const expected=[pp(r.rate_delta),s,pp(r.total_delta),pp(r.production_delta),pp(r.tail_delta),pp(r.cycles_delta),cycles];
 check(expected.every((x,j)=>content(id,i,j+1)===x),'contrast values at '+id+' '+i);
 comparisons++;
}
const arms=['solver','publish','final','periodic','spin','private','live','both'];
for(const host of ['Hosted','Fixed'])for(const s of ['','A','B'])for(const c of ['all',8,23,24,27]){
 change('environment',host);change('suite',s);change('work',c);
 const panel=host+(s?' '+s:''),chosen=r=>r.panel===panel&&String(r.case)===String(c);
 const data=D.diagnostic.filter(chosen);
 check(data.length===16&&data.every(r=>r.n===32*(s?10:20)*(c==='all'?4:1)),'diagnostic counts');
 for(const k of ['late','producer_late','late_both','median','p95','worker_cycles_median']){
  change('metric',k);
  const bars=[...document.querySelectorAll('#bars strong')];
  check(bars.length===16&&rows('placements')===8,'diagnostic layout');
  for(const [i,b] of bars.entries()){
   const mode=arms[i>>1],p=i%2?'sibling':'split';
   const t=data.find(r=>r.mode===mode&&r.place===p);
   const v=['median','p95','worker_cycles_median'].includes(k)?t[k]:100*t[k]/t.n;
   const val=k==='worker_cycles_median'?(v>=1e6?(v/1e6).toFixed(2)+'M':v>=1e3?(v/1e3).toFixed(1)+'k':commas(v)):v.toFixed(2)+'%';
   check(b.dataset.arm===mode&&b.dataset.place===p&&b.textContent===val,'diagnostic metric '+panel+' '+c+' '+mode+' '+p+' '+k);
   barsSeen++;
  }
 }
 for(const [i,m] of arms.entries())contrastMatches('placements',i,D.placement.find(r=>chosen(r)&&r.mode===m));
 check(rows('crossover')===8,'crossover layout');
 for(const [i,m] of arms.entries()){
  const r=D.crossover.find(r=>String(r.case)===String(c)&&r.mode===m);
  check(r.n===(c==='all'?512:128),'crossover counts');
  check([r.split_first_rate,r.sibling_first_rate,r.split_first_total,r.sibling_first_total].every((x,j)=>content('crossover',i,j+1)===pp(x)),'crossover values');
 }
 for(const place of ['split','sibling']){
  change('place',place);
  const pairs=D.paired.filter(r=>chosen(r)&&r.place===place);
  check(pairs.length===9&&rows('stage')===9&&rows('refs')===8,'contrast layout');
  for(const [i,r] of pairs.entries()){
   check((r.low==null)===(host==='Fixed'),'ranges for hosted jobs only');
   contrastMatches('stage',i,r);
  }
  for(const [i,m] of arms.entries()){
   const r=data.find(r=>r.place===place&&r.mode===m);
   check(content('refs',i,1)===String(r.late)&&content('refs',i,7)===String(r.late_both),'late count sensitivity');
  }
 }
 if(c===27)widths();
}
check(cellsSeen===1792&&barsSeen===2880&&comparisons===780,'coverage');
check(!document.body.innerText.match(/\b(NaN|undefined|Infinity)\b/),'invalid display value');
document.documentElement.setAttribute('data-verified','yes');
})();
</script>"""

def run():
    chrome=os.environ.get("CHROME_BIN") or shutil.which("google-chrome") or shutil.which("chromium")
    if not chrome:raise RuntimeError('Set CHROME_BIN to a Chromium-compatible browser')
    page=Path(__file__).with_name('VERIBIOTA-059.html').read_text(encoding='utf8')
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
            print('Browser passed at width',width,'including 1,792 grid values, 2,880 diagnostic bars, 780 contrasts and 40 crossover summaries.')

if __name__=='__main__':
    if not __debug__:raise RuntimeError("Enable assertions")
    run()
