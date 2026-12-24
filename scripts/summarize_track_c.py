"""Recompute the Track C diagnostic tables from saved result files and the paired audit.

usage: summarize_track_c.py <dir with *.results.json, *.start.json, *.replicates.log, comparison.json> [<output dir>]"""
import statistics,collections,math,hashlib,json,csv,pathlib,datetime,sys
P=pathlib.Path
SRC=OUT=P(".")
def rd(f):return json.loads((SRC/f).read_text())
def digest(f):return hashlib.sha256(P(f).read_bytes()).hexdigest()
def avg(v):return statistics.mean(list(v))
def percentile(v,p):
 x=sorted(v)
 return x[math.ceil(p*len(v))-1]
def writecsv(file,rows):
 with (OUT/file).open('w',newline='') as f:
  w=csv.DictWriter(f,fieldnames=list(rows[0]))
  w.writeheader()
  for line in rows:
   w.writerow({k:round(v,8) if isinstance(v,float) else v for k,v in line.items()})
def question(row):
 t=row['audit']
 required=dict(t['gold'])
 got={k for k,rank in required.items() if rank}
 eligible=set(t['eligible_gold'])
 visible=set(t['visible_gold'])
 raw={k for k,ok in t['returned']}
 missed=set(required)-got
 ids=row['retrieved_ids']
 assert all((ids.index(k)+1 if k in ids else None)==rank for k,rank in t['gold']+t['competitors'])
 assert len(set(ids))==len(ids)<=5
 assert abs(row['recall_at_k']-len(got)/len(required))<1e-8
 assert got<=raw and eligible<=visible
 first=min([rank for k,rank in t['gold'] if rank],default=999)
 comp=min([rank for k,rank in t['competitors'] if rank],default=999)
 edges=sum(e['from'] in got and e['to'] in got for e in t['edges'])
 return dict(question_id=row['question_id'],scenario=t['scenario'],gold=len(required),hits=len(got),r3=sum(bool(pos and pos<=3) for pos in required.values())/len(required),r5=row['recall_at_k'],p5=len(got)/5,full=int(not missed),hit=int(first<comp),first=first,comp=comp,edges=edges,total_edges=len(t['edges']),edge_rate=edges/len(t['edges']) if t['edges'] else None,absent_visible=len(missed-visible),excluded=len(missed & (visible-eligible)),ranked_out=len((missed & eligible)-raw),raw_dropped=len(missed & raw),missed=' '.join(sorted(missed)),retrieved=' '.join(ids),raw_count=len(t['returned']),leaks=sum(not ok for k,ok in t['returned']),duplicate_count=len(t['returned'])-len(raw))
def one(arm,a):
 e=a['usage']['evaluation'];t=a['usage']['totals']
 qs=[question(row) for row in a['results']]
 traces=[q['audit'] for q in a['results']]
 confirmations=[v for u in traces for v in u['confirmed_after_us']]
 assert len(confirmations)==len(e['writtenEvents'])==e['events']==1558
 assert a['settings']['mode']==arm and a['settings']['activationNoiseScale']==0 and not a['settings']['memoryConsolidation']
 assert a['settings']['apiCommit']==e['apiCommit'] and e['writerCommits']==[e['apiCommit']]
 assert len(set(q['question_id'] for q in qs))==len(qs)==500
 why=[q for q in qs if q['scenario']=='lineage']
 prov=[q for q in qs if q['scenario']=='provenance']
 measures={z['name']:z for z in a['team']}
 assert len(why)==90 and len(prov)==110
 assert sum(q['hit'] for q in prov)==measures['provenance accuracy']['events']
 assert abs(avg(q['p5'] for q in qs)-measures['precision@5']['estimate'])<1e-8
 assert abs(avg(q['edge_rate'] for q in why)-measures['lineage edge recall']['estimate'])<1e-8
 assert sum(q['full'] for q in why)==measures['lineage chain complete']['events']
 assert sum(q['comp']<999 for q in why)==measures['lineage decoy hit']['events']
 for scenario,name in [('supersede','supersession correctness'),('control_keep','control: older fact stands'),('control_as_of','control: point in time'),('leaver','leaver recall')]:
  assert sum(q['hit' if scenario!='leaver' else 'full'] for q in qs if q['scenario']==scenario)==measures[name]['events']
 m=dict(arm=arm,index=a['index'],recall3=avg(q['r3'] for q in qs),recall5=avg(q['r5'] for q in qs),precision5=avg(q['p5'] for q in qs),full=sum(q['full'] for q in qs),why_recall=avg(q['r5'] for q in why),edges=sum(q['edges'] for q in why),per_decision=avg(q['edge_rate'] for q in why),chains=sum(q['full'] for q in why),original=sum(q['full'] for q in why if q['gold']==3),reversal=sum(q['full'] for q in why if q['gold']==5),provenance=sum(q['hit'] for q in prov),original_present=sum(q['full'] for q in prov),decoys=measures['lineage decoy hit']['events'],supersession=measures['supersession correctness']['events'],keep=measures['control: older fact stands']['events'],asof=measures['control: point in time']['events'],leaver_shared=measures['leaver recall']['events'],leaver_leaks=measures['leaver leak']['events'])
 m.update({k:sum(q[k] for q in qs) for k in ['gold','hits','absent_visible','excluded','ranked_out','raw_dropped','raw_count','duplicate_count','leaks']})
 m.update({'miss_'+role:sum(src.endswith('-'+key) for q in why for src in q['missed'].split()) for key,role in zip('tcdnr',['trigger','constraint','decision','reason','reversal'])})
 m.update(p50_ms=a['latency_p50_us']/1000,p95_ms=a['latency_p95_us']/1000,concurrency=a['concurrency'],confirm50_s=percentile(confirmations,.5)/1e6,confirm95_s=percentile(confirmations,.95)/1e6,settle50_s=percentile([u['settle_us'] for u in traces],.5)/1e6,settle95_s=percentile([u['settle_us'] for u in traces],.95)/1e6)
 m.update({k:avg(u[k] for u in traces) for k in ['returned_bytes','injected_bytes','returned_cl100k','injected_cl100k']})
 m.update({k:sum(u[k] for u in traces) for k in ['empty','retries','source_text_fallbacks']})
 m.update({k:(avg(u['traversal'][k] for u in traces) if all(k in u['traversal'] for u in traces) else None) for k in ['graphOps','graphQueries','graphMs','nodesVisited','rounds','hopsUsed','extraCandidates','tokensUsed']})
 m.update(events=e['events'],written=e['written'],candidates=e['candidates'],unknown_writers=e['unknownWriters'],model_calls=t['calls'],replay_misses=t['replayMisses'],writer_digest=e['sha256'])
 return m,{q['question_id']:q for q in qs}

def run(src=None,out=None):
 global SRC,OUT
 SRC=P(src or '.');OUT=P(out or src or '.')
 arms=['rerank','aggr']
 compare=rd('comparison.json')
 assert len(compare)==5
 ms=[]; qs={}; common=None
 for arm in arms:
  data=rd(arm+'.results.json')
  start=rd(arm+'.start.json')
  run=data['run']
  assert run['stream_sha256']==start['stream_sha256']
  assert all(start[k]==run['provenance'][k] for k in ['executable_sha256','gold_sha256'])
  assert run['replicates']==5 and run['top_k']==5 and run['seed']==0 and not run['skip_user_scope'] and run['provenance']['generator_seed']==1
  assert run['cognoscenti_commit']==start['deployment']['build']
  audits=data['systems'][0]['audits']
  assert len(audits)==5
  log=[item['audit'] for item in map(json.loads,(SRC/(arm+'.replicates.log')).open()) if item['event']=='finished']
  assert len(log)==5
  for i,a in enumerate(audits):
   assert a['index']==i and a['settings']['apiCommit']==start['deployment']['api']
   settings={k:v for k,v in a['settings'].items() if k!='mode'}
   if common is None:common=settings
   assert settings==common
   m,qs[arm,i]=one(arm,a)
   l,q=one(arm,log[i])
   assert q==qs[arm,i] and m==l
   ms.append(m)
 assert len({m['writer_digest'] for m in ms})==1
 writecsv('replicates.csv',ms)
 pairs=[];cases=[];sources=[]
 for i,comparison in enumerate(compare):
  ref=qs['rerank',i];new=qs['aggr',i]
  assert ref.keys()==new.keys()
  deltas=[]
  def stages(arm):
   result=rd(arm+'.results.json')['systems'][0]['audits'][i]['results']
   return {(r['question_id'],k):('retrieved' if rank else 'dropped by adapter' if k in dict(r['audit']['returned']) else 'outside returned ranks' if k in r['audit']['eligible_gold'] else 'filtered' if k in r['audit']['visible_gold'] else 'outside visible pool') for r in result if r['audit']['scenario']=='lineage' for k,rank in r['audit']['gold']}
  left,right=stages('rerank'),stages('aggr')
  assert len(left)==360 and left.keys()==right.keys()
  for k,src in sorted(left):
   sources.append(dict(index=i,question_id=k,source=src,role=dict(t='trigger',c='constraint',d='decision',n='reason',r='reversal')[src[-1]],rerank=left[k,src],aggr=right[k,src]))
  for key in sorted(ref):
   l,r=ref[key],new[key]
   assert l['scenario']==r['scenario']
   delta=r['r5']-l['r5']
   if l['scenario']=='lineage':deltas.append(r['edge_rate']-l['edge_rate'])
   case=dict(index=i,question_id=key,scenario=r['scenario'],gold=r['gold'],aggr_minus_rerank_recall=delta)
   for field in ['r3','r5','p5','full','hit','edges','absent_visible','excluded','ranked_out','raw_dropped','missed','retrieved','leaks']:
    case['rerank_'+field]=l[field]
    case['aggr_'+field]=r[field]
   cases.append(case)
  def discord(s,field,sign):
   return sum((new[k][field]-ref[k][field])*sign>0 for k in ref if not s or ref[k]['scenario']==s)
  pair=dict(index=i,recall_win=discord(None,'r5',1),recall_tie=sum(ref[k]['r5']==new[k]['r5'] for k in ref),recall_loss=discord(None,'r5',-1),mean_gain=avg(new[k]['r5']-ref[k]['r5'] for k in ref),edge_gain=avg(deltas))
  for label,scenario,field in [('chain_complete','lineage','full'),('full_recall',None,'full'),('prov','provenance','hit')]:
   for side,sign in [('only_record',-1),('only_replay',1)]:
    d=discord(scenario,field,sign)
    assert d==comparison['binary'][label][side]
    pair[label+'_'+side]=d
  if i==0:assert abs(comparison['lineage_replay_minus_record']['estimate']-avg(deltas))<1e-8
  pairs.append(pair)
 writecsv('question-pairs.csv',cases)
 writecsv('pairs.csv',pairs)
 writecsv('lineage.csv',sources)
 print('Paired recall wins/ties/losses, gain in pp, edge gain, AGGR-only chains, rerank-only chains')
 for p in pairs:print(*[p[k] for k in ['index','recall_win','recall_tie','recall_loss']],round(p['mean_gain']*100,4),round(p['edge_gain']*100,4),p['chain_complete_only_replay'],p['chain_complete_only_record'])
 for arm in arms:
  rows=[m for m in ms if m['arm']==arm]
  ref=qs[arm,0]
  print(arm,'variability in full recall, recall and provenance',*[sum(len({qs[arm,i][k][field] for i in range(5)})>1 for k in ref if not s or ref[k]['scenario']==s) for field,s in [('full',None),('r5',None),('hit','provenance')]])
  for k in rows[0]:
   if k in ['arm','index','writer_digest'] or rows[0][k] is None:continue
   vs=[r[k] for r in rows]
   print(k,' '.join(str(round(v,6)) for v in vs) if len(set(vs))>1 else vs[0],round(avg(vs),6) if len(set(vs))>1 else '')
if __name__=='__main__':run(*sys.argv[1:3])

