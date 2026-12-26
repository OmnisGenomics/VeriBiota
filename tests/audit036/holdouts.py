# Seed fixed before timing. Draw shapes and formula operands independently.
import random,json
rng=random.Random(360026)
cases=[]
for i in range(6):
    lo,hi=[(10,15),(12,16),(15,20),(18,24),(22,28),(25,32)][i]
    shape=[rng.randint(lo,hi),rng.randint(lo,hi+1),rng.randint(lo+3,hi+6)]
    fields=[1,1,2,2,3,3][i]
    source=rng.choice("abc"[:fields])
    den=rng.choice("abc"[:fields])
    coeff=rng.choice("pqk")
    power=rng.choice([2,3,4,5,7,8,11,13])
    form=['{c}*a/(p+a*a)','{c}*(p*a)^{n}/(q+a)','{c}*({s}*q)^{n}/(p+{b})','{c}*(a-b)/(p+{b})','{c}*({s}*q)^{n}/(p+{s}*q)','{c}*(q*(a+b))^{n}/(p+{b})'][i]
    cases.append(dict(shape=shape,fields=fields,formula=form.format(c=coeff,n=power,s=source,b=den)))
print(json.dumps(cases,indent=2))