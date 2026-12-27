"""Offline Chromium checks for VERIBIOTA-061. Set CHROME_BIN to override.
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
const misses=D.cells.filter(r=>r.mode==='Fused'&&!r.passed);
check(rows('cpuGroups')===4&&rows('score')===4&&rows('failed')===misses.length,"primary rows");
check($('headline').textContent.includes((112-misses.length)+' of 112'),'pass count');
check($('missbox').hidden===(misses.length===0),'misses visibility');
check($('links').querySelectorAll('a').length===3,'source links');
for(const name of ['valid','rejected','bitwise'])check($('audit').textContent.includes(commas(D.totals[name])),'audit totals');
const panels=['Linux A','Linux B','Windows A','Windows B'];
for(const [i,p] of panels.entries()){
 const v=D.panels.find(r=>r.panel===p&&r.mode==='Fused');
 for(const [k,size] of ['small','midsize','large'].entries())check(content('cpuGroups',i,k+1)===Number(D.cpu_groups.find(r=>r.panel===p&&r.group===size).saving_pct).toFixed(2)+'%','CPU by size');
 check(content('score',i,0)===p&&content('score',i,1)===v.passed+'/28'&&content('score',i,2)===q(v.median,5)&&content('score',i,3)===q(v.p95,10)&&content('score',i,4)===q(v.saving,22,2)&&content('score',i,5)===v.jobs+'/10','panel metrics');
}
check(D.primary==='Fused'&&$('mode').value==='Fused'&&$('measure').value==='p95','primary selection');
check(D.audits.length===24&&rows('verified')===6&&rows('policies')===8,'policy tables');
const source='https://github.com/OmnisGenomics/VeriBiota/';
const urls=['commit/'+D.commit,...D.runs.map(x=>'actions/runs/'+x)];
check([...document.querySelectorAll('#links a')].every((a,i)=>a.href===source+urls[i]&&!a.href.includes('undefined')),'source URLs');
check([...document.querySelectorAll('nav a')].every(a=>document.querySelector(a.hash)),'section links');
const sum=(list,k)=>list.reduce((n,a)=>n+Number(a[k]),0);
for(const [i,m] of ['Fused','Wide','FusedBoth','Both','Spin','Immediate','Duplicate','Solver'].entries()){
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
check($('builds').textContent.includes(String(D.tests)+' Rust tests'),'tests');
check(D.modes.join(' ')==='Solver Duplicate Immediate Spin Wide Fused Both FusedBoth','mode order');
check(rows('cpuTotals')===4&&$('cpuChart').querySelectorAll('.bar').length===8,'CPU layout');
check(rows('fusionRows')===28&&rows('cohortTable')===4,'fusion layout');
const wk=[0,1,2,8,18,23,26];
const modes=['Wide','Fused'];
for(let i=0;i<28;i++){
 const v=D.fusion.find(r=>r.case===i);
 const z=D.shapes.find(r=>r.case===i);
 check(v.calls===3840&&v.rates===v.fused_rates&&v.hits===v.calls*v.per_run,'coverage');
 const expected=[String(i).padStart(2,'0'),z.shape,z.fields,v.fused_rates+' / '+v.rates,commas(v.per_run),commas(v.hits)];
 check(expected.every((x,j)=>content('fusionRows',i,j)===String(x)),'fusion row '+i);
}
const frows=D.cells.filter(x=>x.mode==='Fused'),wrows=D.cells.filter(x=>x.mode==='Wide');
const lowerCount=frows.filter(x=>x.p95<wrows.find(y=>x.case===y.case&&x.panel===y.panel).p95).length;
const tiles=[sum(D.fusion,'covered')+' / 28',lowerCount+' / 112',sum(wrows,'passed')+' → '+sum(frows,'passed'),commas(sum(wrows,'late'))+' → '+commas(sum(frows,'late'))];
check(tiles.every((x,j)=>$('pairStats').querySelectorAll('b')[j].textContent===x),'fusion totals');
let compared=0;
for(const [i,p] of panels.entries()){
 const chart=$('cpuChart').children[i];
 const w=D.panels.find(r=>r.panel===p&&r.mode==='Wide');
 const f=D.panels.find(r=>r.panel===p&&r.mode==='Fused');
 const sec=x=>(x/1e9).toFixed(3)+' s';
 check([p,sec(f.immediate_ns),sec(w.cpu_ns),sec(f.cpu_ns),pp(f.saving-w.saving)+' pp',f.jobs+' / 10'].every((x,j)=>content('cpuTotals',i,j)===x),'CPU table');
 for(const [j,v] of [w,f].entries()){
  const b=chart.querySelectorAll('.bar')[j];
  check(b.textContent===q(v.saving,22,2)&&b.dataset.name===v.mode,'CPU bar');
 }
 const grp=D.cpu_groups.find(r=>r.group==='all'&&r.panel===p);
 check(content('cpuGroups',i,4)===(100*grp.fused_zero/grp.calls).toFixed(2)+'%','zero counters');
 const all=m=>D.cells.filter(x=>x.panel===p&&x.mode===m).sort((a,b)=>a.case-b.case);
 const a=all('Wide'),b=all('Fused');
 const up=a.filter((r,c)=>!r.passed&&b[c].passed).length,down=a.filter((r,c)=>r.passed&&!b[c].passed).length;
 const summary=[p,w.passed+'/28',f.passed+'/28',up,down,commas(sum(a,'late')),commas(sum(b,'late')),a.filter((r,c)=>r.p95>b[c].p95).length+'/28'];
 check(summary.every((x,j)=>content('cohortTable',i,j)===String(x)),'panel comparison');
 const button=document.querySelectorAll('[data-panelpick]')[i];
 button.click();
 check(button.getAttribute('aria-pressed')==='true'&&button.textContent===p,'comparison panel');
 change('cohort','focus');change('ranking','case');
 check(rows('compareRows')===7&&wk.every((c,j)=>+content('compareRows',j,0)===c),'Windows subset');
 change('cohort','changed');
 check($('compareRows').querySelectorAll('button').length===up+down,'changed subset');
 change('cohort','miss');
 check($('compareRows').querySelectorAll('button').length===a.filter((r,c)=>!r.passed||!b[c].passed).length,'misses subset');
 change('cohort','all');
 for(const k of ['median','p95','late','production','worker','handoff','cpu']){
  change('pairMeasure',k);
  check(rows('compareRows')===28,'all comparison rows');
  for(let c=0;c<28;c++){
   const g=D.cpu_groups.find(x=>x.panel===p&&+x.group===c);
   const ref=+g.immediate_ns;
   const h=k==='median'?5:k==='p95'?10:0;
   const val=(r,m)=>k==='cpu'?ref?100*(ref-g[m+'_ns'])/ref:null:h?r[k]:100*r[k]/r.n;
   const wide=val(a[c],'wide'),fused=val(b[c],'fused');
   const fmt=x=>x===null?'—':h?q(x,h,2):x.toFixed(2)+'%';
   check(+content('compareRows',c,0)===c&&content('compareRows',c,2)===fmt(wide)&&content('compareRows',c,3)===fmt(fused)&&content('compareRows',c,5)===pp(fused==null?null:fused-wide),'comparison row '+c+' '+p+' '+k);
   compared++;
  }
 }
 change('pairMeasure','p95');
 for(const kind of ['delta','improve','regress']){
  change('ranking',kind);
  const order=a.map((r,c)=>({c,x:kind==='delta'?Math.abs(r.p95-b[c].p95):kind==='improve'?r.p95-b[c].p95:b[c].p95-r.p95})).sort((u,v)=>v.x-u.x||u.c-v.c);
  check(order.every((r,i)=>r.c===+content('compareRows',i,0)),'comparison ranking');
 }
}
check(compared===784,'comparison coverage');
change('ranking','case');change('cohort','focus');
$('compareRows').querySelectorAll('[data-jump]')[5].click();
check($('id').value==='23'&&$('mode').value==='Fused','comparison to grid');
$('fusionRows').querySelectorAll('[data-jump]')[8].click();
check($('id').value==='8'&&$('mode').value==='Fused','coverage to grid');
$('diagnosticLink').click();
check(document.activeElement===$('wStudy')&&$('wCase').value==='8','grid to diagnostic');
widths();
for(const button of document.querySelectorAll('[data-fail]')){
 button.click();check($('id').value===button.dataset.fail&&$('mode').value==='Fused','miss navigation');
}
let cellsSeen=0,barsSeen=0,comparisons=0;
for(const m of ['Wide','FusedBoth','Both','Fused','Spin','Immediate','Duplicate','Solver']){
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
  for(const id of (m==='Fused'&&k==='p95'?Array.from({length:28},(_,i)=>i):[0,8,23,24,27])){
   change('id',id);
   check(rows('detail')===4,'primary detail');
   check($('shapedetail').textContent.includes(commas(D.shapes.find(r=>r.case===id).values)+' values'),'shape');
   check(rows('omit')===Number(m==='Wide'||m==='Fused')*4,'omission view');
   const positions=D.positions.filter(r=>r.case===id&&r.mode===m);
   check($('pairs').querySelectorAll('tbody tr').length===(positions.length?4:0),'pairs');
   for(const [index,p] of panels.entries()){
    const v=expected.get(p+' '+id);
    check(content('detail',index,2)===q(v.p95,10,4)&&content('detail',index,4)===String(v.production),'workload detail');
    if(m==='Fused'){
      const timing=D.matched_groups.find(r=>r.group===String(id)&&r.panel===p);
      const rate=D.primary_contrasts.find(r=>r.group===String(id)&&r.panel===p);
      check(content('fixedStep',index,1)===commas(timing.n)&&content('fixedStep',index,2)===pp(+timing.residual_change_us)&&content('fixedStep',index,6)===pp(+timing.total_change_us),'fixed launch step');
      check(content('pairedRate',index,2)===String(v.late)&&content('pairedRate',index,3)===pp(+rate.late_change_pp),'paired late rate');
      const d=D.solver_sensitivity.find(r=>+r.case===id&&r.panel===p);
      const top=D.byjob.filter(r=>r.case===id&&r.panel===p&&r.mode==='Fused').sort((a,b)=>b.late-a.late||a.job-b.job).slice(0,3);
      check(content('references',index,1)===q(v.p95,10)&&content('references',index,3)===q(+d.mean_ref_p95,10),'reference sensitivity');
      check(content('references',index,6)===sum(top,'late')+' / '+v.late,'top three');
    }
    check($('referenceBox').hidden===(m!=='Fused'),'reference visibility');
    if(['Wide','Fused'].includes(m)){
      const jobs=D.byjob.filter(r=>r.case===id&&r.panel===p&&r.mode===m);
      const top=jobs.sort((x,y)=>y.late-x.late||x.job-y.job)[0];
      check(jobs.length===10&&content('omit',index,1)===String(top.job)&&content('omit',index,5)===q(top.omit_p95,10),'omission data');
    }
   }
   check($('diagnosticLink').hidden===(!wk.includes(id)),'diagnostic link visibility');
  }
 }
}
check(D.cross.length===16&&D.targets.length===28&&D.effects.length===8,'Windows study rows');
const calls=sum(D.cross,'n')+sum(D.targets.filter(x=>![0,8].includes(+x.case)),'n');
check(calls===60160&&[calls,2*calls].every(x=>$('diagAudit').textContent.includes(commas(x))),'separate totals');
const ids=[[0,0],[0,8],[8,0],[8,8]];
for(const p of panels.slice(2)){
 change('wPanel',p);
 const target=(id,m)=>D.targets.find(r=>+r.case===id&&r.mode===m&&r.panel===p);
 check(rows('effects')===4,'effects layout');
 for(let j=0;j<4;j++){
  const m=modes[j%2],factor=j<2?'Producer':'Verifier';
  const r=D.effects.find(v=>v.mode===m&&v.factor===factor&&v.panel===p);
  const expected=[factor,m,pp(+r.delta),pp(+r.low)+' to '+pp(+r.high),r.wins+' / 10'];
  check(expected.every((x,i)=>content('effects',j,i)===x),'Windows effects');
  comparisons++;
 }
 for(const k of ['p95','median','late','production','worker','handoff','late_both','solver_us','worker_us']){
  change('wMetric',k);
  const visual=[...document.querySelectorAll('#crossChart .bar')];
  check(visual.length===8&&rows('targets')===7,'diagnostic layout');
  const time=k.endsWith('_us'),h=k==='p95'?10:k==='median'?5:0;
  const value=r=>time||h?+r[k]:100*r[k]/r.n;
  const fmt=v=>time?v.toFixed(2)+' µs':h?q(v,h,2):v.toFixed(2)+'%';
  for(const [i,b] of visual.entries()){
   const [prod,ver]=ids[i>>1],m=modes[i%2];
   const r=D.cross.find(x=>x.panel===p&&x.mode===m&&+x.producer===prod&&+x.verifier===ver);
   check(+r.n===2560&&b.dataset.name===m&&b.textContent===fmt(value(r))&&b.getAttribute('aria-label').startsWith('P'+prod+' · V'+ver+', '+m+','),'diagnostic bar '+p+' '+prod+' '+ver+' '+m+' '+k);
   barsSeen++;
  }
  for(const [i,id] of wk.entries()){
   const a=target(id,'Wide'),b=target(id,'Fused');
   check(+a.n===([0,8].includes(id)?2560:960)&&+a.n===+b.n,'Windows counts');
   const expected=[String(id).padStart(2,'0'),D.shapes.find(r=>r.case===id).shape,commas(a.n),fmt(value(a)),fmt(value(b)),pp(value(b)-value(a)),commas(a.late),commas(b.late)];
   check(expected.every((x,j)=>content('targets',i,j)===x),'Windows table values');
  }
  widths();
 }
 for(const [i,id] of wk.entries()){
  $('targets').querySelectorAll('button')[i].click();
  check(rows('stages')===2&&$('wCase').value===String(id),'stage layout');
  for(const [j,m] of modes.entries()){
   const r=target(id,m);
   const expected=[m,q(+r.median,5),q(+r.p95,10),commas(r.late)+' / '+commas(r.n),r.production,r.worker,r.handoff,r.late_both,(+r.solver_us).toFixed(2),(+r.worker_us).toFixed(2)];
   check(expected.every((x,k)=>content('stages',j,k)===String(x)),'Windows stages');
   check(+r.late===+r.production+(+r.worker)+(+r.handoff),'late split');
  }
  $('toPrimary').click();
  check(+$('id').value===id&&$('mode').value==='Fused','diagnostic to grid');
 }
}
check(cellsSeen===1792&&barsSeen===144&&comparisons===8,'coverage');
for(const d of document.querySelectorAll('details:not([hidden])'))d.open=true;
widths();
check(!document.body.innerText.match(/\b(NaN|undefined|Infinity)\b/),'invalid display value');
document.documentElement.setAttribute('data-verified','yes');
})();
</script>"""

def run():
    chrome=os.environ.get("CHROME_BIN") or shutil.which("google-chrome") or shutil.which("chromium")
    if not chrome:raise RuntimeError('Set CHROME_BIN to a Chromium-compatible browser')
    page=Path(__file__).with_name('VERIBIOTA-061.html').read_text(encoding='utf8')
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
            print('Browser passed at width',width,'including 1,792 grid values, 784 Fused vs Wide comparisons, 8 CPU bars, 144 Windows diagnostic bars and 8 effects.')

if __name__=='__main__':
    if not __debug__:raise RuntimeError("Enable assertions")
    run()
