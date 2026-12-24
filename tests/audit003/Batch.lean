import Biosim.Engine.Checks
open Lean Biosim.Engine.Checks

def verdicts (line : String) : Except String String := do
  let j ← Json.parse line
  let b ← Biosim.IO.Checks.Bundle.fromJson? j
  let names : Array String ← fromJson? (← j.getObjVal? "species")
  let raw ← (← j.getObjVal? "state").getArr?
  let values ← raw.toList.mapM fun v => do
    match v with
    | .num n => pure n.toFloat
    | _ => throw "bad state"
  if names.size != values.length then throw "width"
  let snap := Snapshot.ofList (names.toList.zip values)
  let mut plain := false
  let mut loaded := false
  for check in b.checks do
    let cfg : RuntimeConfig := match check with
      | .linearInvariant spec => { linearBaselines := [(spec.name, spec.baseline)] }
      | _ => {}
    let a := evaluate {} check [snap]
    let c := evaluate cfg check [snap]
    plain := plain || a.violated?
    loaded := loaded || c.violated?
  return s!"{plain} {loaded} {b.checks.length}"

def main : IO Unit := do
  let h ← IO.getStdin
  repeat
    let line ← h.getLine
    if line.isEmpty then break
    match verdicts line with
    | .ok result => IO.println result
    | .error msg => throw (IO.userError msg)
