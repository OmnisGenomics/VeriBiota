"""Optional offline Chromium checks for VERIBIOTA-058. Set CHROME_BIN to override.
For headless shell builds without --dump-dom, use --playwright with Playwright installed.
"""
from pathlib import Path
import os,shutil,subprocess,tempfile,sys

test = r"""<script>
(function(){
const check=(ok,msg)=>{if(!ok)throw new Error(msg)};
const change=(id,v)=>{$(id).value=v;$(id).dispatchEvent(new Event("change"))};
const rows=id=>$(id).rows.length;
const content=(id,i,j)=>$(id).rows[i].cells[j].textContent;
check(D.cells.length===896&&D.panels.length===32,"primary data");
check(D.diagnostic.length===198&&D.paired.length===231,"diagnostic data");
check(D.delta.length===145&&D.gates.length===10,"paired data");
check(rows('score')===8&&rows('outcomes')===4&&rows('robust')===10,"primary rows");
check(rows('failed')===D.cells.filter(r=>['Pause','Both'].includes(r.mode)&&!r.passed).length,"missed workload count");
for (let i=0;i<8;i++){
 const v=D.panels.find(r=>r.panel===panes[i>>1]&&r.mode===['Both','Pause'][i%2]);
 check(content('score',i,2)===v.passed+'/28'&&content('score',i,4)===precise(v.p95,10).replace('&lt;','<').replace('&gt;','>')&&content('score',i,5)===precise(v.saving,22,2).replace('&lt;','<').replace('&gt;','>'),'panel metrics');
}
check(document.documentElement.scrollWidth<=innerWidth+1,'page width');
for(const button of document.querySelectorAll('[data-fail]')){
 button.click();check($('id').value===button.dataset.fail&&$('mode').value===button.dataset.mode,'miss navigation');
}
for(const m of ['Pause','Both','Early','Wide','Spin','Immediate','Duplicate']){
 change('mode',m);
 for(const k of ['p95','median']){
  change('measure',k);
  const buttons=[...document.querySelectorAll('[data-i]')];
  check(buttons.length===112,'workload grid');
  const expected=new Map(D.cells.filter(r=>r.mode===m).map(r=>[r.panel+' '+r.case,r]));
  for(const button of buttons){
   let v=expected.get(panes[+button.dataset.panel]+' '+button.dataset.i)[k];
   check(button.textContent===v.toFixed(2)&&button.classList.contains('over')===(v>=(k==='median'?5:10)),'workload cell');
  }
  buttons[0].click();
  check($('id').value==='0'&&document.querySelectorAll('.pick').length===4,'grid navigation');
  for(const id of [0,8,19,27]){
   change('id',id);
   check(rows('detail')===4&&rows('local')===4&&rows('effort')===4,'primary detail');
   check($('shapedetail').textContent.includes(num(D.shapes[id].values)+' values'),'shape');
   check(content('effort',0,2)===sign(D.worker.find(r=>r.panel===panes[0]&&r.case===id&&r.position==='all').effort_delta_pct)+'%','worker effort');
   check(rows('omit')===Number(m==='Both'||m==='Pause')*4,'omission view');
   const positions=D.positions.filter(r=>r.case===id&&['Both','Pause'].includes(r.mode));
   check($('pairs').querySelectorAll('tbody tr').length===(positions.length?4:0),'pairs');
   for(const [index,p] of panes.entries()){
    const v=expected.get(p+' '+id);
    check(content('detail',index,2)===fmt(v.p95,4),'p95 detail');
   }
  }
 }
}
for(const s of ['Hosted','Hosted A','Hosted B'])for(const c of ['all',0,8,9,14,15,19,22,23,24,25]){
 change('suite',s);change('work',c);
 const data=D.diagnostic.filter(r=>r.panel===s&&String(r.case)===String(c));
 check(data.length===6&&data.every(r=>r.n===960*(s==='Hosted'?2:1)*(c==='all'?10:1)),'diagnostic count');
 for(const k of ['late','producer_late','late_both','median','p95']){
  change('metric',k);
  const bars=[...document.querySelectorAll('.bar strong')];
  check(bars.length===6&&rows('stage')===7&&rows('refs')===6,'diagnostic layout');
  for(const [i,name] of ['solver','publish','watch','watch_pause','both','pause'].entries()){
   const t=data.find(r=>r.mode===name);
   const v=['median','p95'].includes(k)?t[k]:100*t[k]/t.n;
   check(bars[i].textContent===fmt(v),'diagnostic metric');
  }
 }
}
check(!document.body.innerText.match(/\b(NaN|undefined|Infinity)\b/),'invalid display value');
check(document.documentElement.scrollWidth<=innerWidth+1,'post-filter width');
document.documentElement.setAttribute('data-verified','yes');
})();
</script>"""

def run():
    chrome=os.environ.get("CHROME_BIN") or shutil.which("google-chrome") or shutil.which("chromium")
    if not chrome:raise RuntimeError('Set CHROME_BIN to a Chromium-compatible browser')
    page=Path(__file__).with_name('VERIBIOTA-058.html').read_text(encoding='utf8')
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
            print('Browser passed at width',width,'including 1,568 primary cells and 990 diagnostic bar values.')

if __name__=='__main__':
    if not __debug__:raise RuntimeError("Enable assertions")
    run()
