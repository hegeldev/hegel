# Hegel report

Records: `{{ report.source }}`{% if report.against %} · compared with `{{ report.against }}`{% endif %}


{% for p in report.properties %}
{% set c = p.current %}

## `{{ c.property }}`

**{{ c.outcome | capitalize }}**{% if c.first_failure_at %} at test case {{ c.first_failure_at | num }} of {{ c.cases | num }}{% else %} after {{ c.cases | num }} test cases{% endif %}.

| Status | Test cases | Share |
|---|---|---|
| passed | {{ c.passed | num }} | {{ (100 * c.passed / c.cases) | pct }} |
| gave up | {{ c.gave_up | num }} | {{ c.gave_up_share | pct }} |
| failed | {{ c.failures | length }} | – |

### Flags

{% for f in p.flags %}
- **{{ f.kind }}** {{ f.message }}
{% else %}
None.
{% endfor %}
{% for f in c.failures %}

### Failure {{ loop.index }}: `{{ f.origin }}`

```
{{ f.message }}
```

Shrunk from {{ f.found_chars | num }} to {{ f.minimal_chars | num }} characters:

```
{{ f.minimal }}
```
{% if f.reproduction_blob %}

Reproduction blob: `{{ f.reproduction_blob }}`
{% endif %}
{% endfor %}
{% if c.gave_up %}

### Gave up: {{ c.gave_up | num }} test cases ({{ c.gave_up_share | pct }})

| Reason | Test cases |
|---|---|
{% for r in c.gave_up_reasons %}
| {{ r.label }} | {{ r.count | num }} |
{% endfor %}

| Features they carried | Test cases |
|---|---|
{% for r in c.gave_up_features[:5] %}
| `{{ r.label }}` | {{ r.count | num }} |
{% endfor %}
{% endif %}
{% if c.features %}

### Features ({{ c.features | length }})

| Feature | Test cases | Share |
|---|---|---|
{% for r in c.features[:25] %}
| `{{ r.label }}` | {{ r.count | num }} | {{ r.share | pct }} |
{% endfor %}
{% if c.features | length > 25 %}
| … {{ c.features | length - 25 }} more | | |
{% endif %}
{% endif %}
{% if c.inputs %}

### Inputs

{{ c.inputs.distinct | num }} distinct of {{ c.inputs.recorded | num }} recorded; {{ c.inputs.repeats | num }} repeats ({{ c.inputs.repeat_share | pct }}); the most common occurred {{ c.inputs.max_repeat }} times.
{% endif %}
{% if c.timing %}

### Timing

| Key | p50 | p90 | p99 | max | total |
|---|---|---|---|---|---|
{% for t in c.timing %}
| `{{ t.key }}` | {{ t.p50 | ms }} | {{ t.p90 | ms }} | {{ t.p99 | ms }} | {{ t.max | ms }} | {{ t.total_s | dp1 }} s |
{% endfor %}
{% endif %}
{% if p.previous %}

### Since the previous run

| Measure | Before | Now | Change |
|---|---|---|---|
{% for ch in p.changes %}
| {{ ch.measure }} | {{ ch.before }} | {{ ch.after }} | {% if ch.delta is not none %}{{ ch.delta | signed }}{% endif %} |
{% endfor %}
{% endif %}
{% if p.missing %}

### Not recorded

{% for m in p.missing %}
- {{ m }}
{% endfor %}
{% endif %}
{% endfor %}
