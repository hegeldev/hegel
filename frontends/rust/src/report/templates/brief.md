{% for p in report.properties %}
{% set c = p.current %}
# {{ c.property }} · {{ c.outcome | upper }}{% if c.first_failure_at %} at test case {{ c.first_failure_at | num }}/{{ c.cases | num }}{% else %} · {{ c.cases | num }} test cases{% endif %}


## Flags
{% for f in p.flags %}
- {{ f.kind }}: {{ f.message }}
{% else %}
- none
{% endfor %}
{% if p.previous %}

## Since the previous run

| Measure | Before | Now | Change |
|---|---|---|---|
{% for ch in p.changes %}
| {{ ch.measure }} | {{ ch.before }} | {{ ch.after }} | {% if ch.delta is not none %}{{ ch.delta | signed }}{% endif %} |
{% endfor %}
{% endif %}
{% for f in c.failures %}

## Failure {{ loop.index }}: {{ f.origin }}

```
{{ f.minimal }}
```
`{{ f.message | clip(300) }}`
{% if f.reproduction_blob %}
Replay: `reproduction_blob` {{ f.reproduction_blob | clip(24) }}
{% endif %}
{% endfor %}
{% if p.missing %}

Not recorded: {% for m in p.missing %}{{ m }}{% if not loop.last %} · {% endif %}{% endfor %}

{% endif %}

{% endfor %}
