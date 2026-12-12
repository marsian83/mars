import json, sys

def merge(target, patch):
    if not isinstance(patch, dict):
        return patch
    merged = dict(target) if isinstance(target, dict) else {}
    for k, v in patch.items():
        if v is None:
            merged.pop(k, None)
        else:
            merged[k] = merge(merged.get(k), v)
    return merged

welcome, topics, replies = None, {}, {}
pending = {}
for path in sys.argv[2:]:
    for line in open(path):
        r = json.loads(line)
        m = json.loads(r['l'])
        if r['d'] == 'out':
            if m['t'] == 'cmd' and 'id' in m:
                pending[m['id']] = m
            continue
        t = m['t']
        if t == 'welcome':
            welcome = m
        elif t == 'snap':
            topics[m['topic']] = {'data': m.get('data'), 'ready': m.get('ready', True)}
        elif t == 'rows':
            topics[m['topic']]['data'] += m['data']
        elif t == 'set' and m['topic'] in topics:
            topics[m['topic']]['data'] = merge(topics[m['topic']]['data'], m['data'])
            topics[m['topic']]['ready'] = True
        elif t in ('ok', 'err') and m.get('id') in pending:
            cmd = pending.pop(m['id'])
            replies.setdefault(cmd['do'], {'t': t, 'data': m.get('data'), 'code': m.get('code'), 'msg': m.get('msg')})
json.dump({'welcome': welcome, 'topics': topics, 'replies': replies}, open(sys.argv[1], 'w'), indent=1, ensure_ascii=False)
print(len(topics), 'topics', len(replies), 'replies')
print(sorted(replies))
