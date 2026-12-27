"""Append eight synthetic holdouts to the 061 test harness, leaving its evaluator frozen."""
import json
from typing import NamedTuple


class Rate(NamedTuple):
    formula: str
    changes: dict[str, int]
    fused: bool


class Trial(NamedTuple):
    shape: tuple[int, int, int]
    fields: int
    rates: tuple[Rate, ...]
    description: str


# Declare the expected dispatch for each complete expression in advance.
# The final two controls include a product in the denominator of a program
# for which the frozen matcher accepts a single field in that position.
_TRIALS = {
    28: Trial((11, 9, 17), 2, (
        Rate("k*(b*p)^7/(q+a)", {"b": -1, "a": 1}, True),
    ), "Whole-volume coefficient field with a right-scaled seventh power."),
    29: Trial((13, 15, 19), 3, (
        Rate("q*(c*b)/(p+a)", {"c": -1, "b": -1, "a": 1}, True),
        Rate("k*a/(p+c*b)", {"a": -1, "b": 1}, True),
    ), "Two rates use the same ordered product in opposite parts of a quotient."),
    30: Trial((16, 19, 29), 2, (
        Rate("q*(p*b)^16/(p+a)", {"b": -1, "a": 1}, True),
    ), "Sixteenth power with distinct numerator and denominator fields."),
    31: Trial((17, 21, 23), 3, (
        Rate("p*(q*(c+a))^7/(q+b)", {"c": -1, "a": -1, "b": 1}, True),
    ), "Seventh power of a scaled sum divided by an offset third field."),
    32: Trial((19, 25, 31), 3, (
        Rate("k*b^2/(q+c)", {"b": -1, "c": 1}, True),
        Rate("q*c*a", {"c": -1, "a": -1, "b": 1}, True),
    ), "A coefficient-weighted square followed by a left-associated product."),
    33: Trial((23, 27, 29), 4, (
        Rate("p*(q*(d+b))^11", {"d": -1, "b": -1, "a": 1}, True),
        Rate("k*c/(q+d)", {"c": -1, "a": 1}, True),
    ), "Two rates update field a on a four-field grid with four publication partitions."),
    34: Trial((18, 21, 27), 3, (
        Rate("k*(p*c)^6/(q+b)", {"c": -1, "b": 1}, True),
        Rate("q*(a*b)/(p+c*c)", {"a": -1, "b": -1, "c": 1}, False),
    ), "Mixed dispatch fuses the sixth power and interprets the product quotient."),
    35: Trial((21, 29, 31), 2, (
        Rate("k*(b*q)^9/(p+a*a)", {"b": -1, "a": 1}, False),
    ), "Full fallback for a spatial coefficient, ninth power and quadratic denominator."),
}


def manifest():
    """Return fresh JSON-compatible records in numeric fixture order."""
    return [dict(case=i, shape=list(t.shape), fields=t.fields, rates=len(t.rates),
                 fused_rates=sum(r.fused for r in t.rates),
                 formulas=[r.formula for r in t.rates], description=t.description)
            for i, t in _TRIALS.items()]


# Hand-written scalar producer, independent of the serialized expressions.
# Both rates read the original stage inputs. Accumulate changes in model order.
_STAGE = """            28=>{
                let v=kappa[i]*ordered_power_v1(a[n+i]*p,7).unwrap()/(q+av);
                out[n+i]-=v;out[i]+=v;
            }
            29=>{
                let b=a[n+i];let c=a[2*n+i];
                let v=q*(c*b)/(p+av);
                out[2*n+i]-=v;out[n+i]-=v;out[i]+=v;
                let w=kappa[i]*av/(p+c*b);
                out[i]-=w;out[n+i]+=w;
            }
            30=>{
                let v=q*ordered_power_v1(p*a[n+i],16).unwrap()/(p+av);
                out[n+i]-=v;out[i]+=v;
            }
            31=>{
                let b=a[n+i];let c=a[2*n+i];
                let v=p*ordered_power_v1(q*(c+av),7).unwrap()/(q+b);
                out[2*n+i]-=v;out[i]-=v;out[n+i]+=v;
            }
            32=>{
                let b=a[n+i];let c=a[2*n+i];
                let v=kappa[i]*ordered_power_v1(b,2).unwrap()/(q+c);
                out[n+i]-=v;out[2*n+i]+=v;
                let w=q*c*av;
                out[2*n+i]-=w;out[i]-=w;out[n+i]+=w;
            }
            33=>{
                let b=a[n+i];let c=a[2*n+i];let d=a[3*n+i];
                let v=p*ordered_power_v1(q*(d+b),11).unwrap();
                out[3*n+i]-=v;out[n+i]-=v;out[i]+=v;
                let w=kappa[i]*c/(q+d);
                out[2*n+i]-=w;out[i]+=w;
            }
            34=>{
                let b=a[n+i];let c=a[2*n+i];
                let v=kappa[i]*ordered_power_v1(p*c,6).unwrap()/(q+b);
                out[2*n+i]-=v;out[n+i]+=v;
                let w=q*(av*b)/(p+c*c);
                out[i]-=w;out[n+i]-=w;out[2*n+i]+=w;
            }
            35=>{
                let v=kappa[i]*ordered_power_v1(a[n+i]*q,9).unwrap()/(p+av*av);
                out[n+i]-=v;out[i]+=v;
            }
"""


def _replace(s, anchor, replacement):
    if s.count(anchor) != 1:
        raise ValueError(f"Expected one 061 source anchor for {anchor!r}")
    return s.replace(anchor, replacement)


def extend(s):
    """Apply only shape, scalar producer, model and expected-hit changes."""
    shapes, laws, coefficients, hits = [], [], [], []
    for i, t in _TRIALS.items():
        z, y, x = t.shape
        if z < 10 or x * y < 64 or min(x, y) < 2 or not 1 <= t.fields <= 4:
            raise ValueError(f"Unsupported replay dimensions for case {i}")
        shapes.append(f"        ([{z},{y},{x}],{t.fields})")
        if any("k" in r.formula for r in t.rates):
            coefficients.append(str(i))
        entries = []
        for r in t.rates:
            changes = json.dumps(r.changes, separators=(",", ":"))
            entries.append(f'law("{r.formula}",json!({changes}),false)')
        laws.append(f"        {i}=>vec![{','.join(entries)}],")
        hits.append(f"{i}=>{sum(r.fused for r in t.rates)}")

    s = _replace(s, "const SHAPES:[([usize;3],usize);28]",
                 f"const SHAPES:[([usize;3],usize);{28 + len(_TRIALS)}]")
    last_shape = "([26,31,32],3)"
    s = _replace(s, last_shape, last_shape + ",\n" + ",\n".join(shapes))
    end_stage = "            _=>unreachable!()\n        }\n    }\n    for (v,&base)"
    s = _replace(s, end_stage, _STAGE + end_stage)
    k_cases = "matches!(id,2|4|12|13|16|17|19|22|24)"
    s = _replace(s, k_cases, k_cases[:-1] + "|" + "|".join(coefficients) + ")")
    end_laws = '        _=>unreachable!()\n    };\n    model["reactions"]'
    s = _replace(s, end_laws, "\n".join(laws) + "\n" + end_laws)
    return _replace(s, "let expressions=if matches!(self.id,4|5|6){2}else{1};",
                    "let expressions=match self.id {4|5|6=>2," + ",".join(hits) + ",_=>1};")
