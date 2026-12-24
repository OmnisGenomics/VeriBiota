import Biosim.IO.Checks

namespace Biosim
namespace Engine
namespace Checks
open Biosim.IO

/-- Snapshot of engine state for runtime check evaluation. -/
structure Snapshot where
  values : List (String × Float)
  deriving Inhabited

namespace Snapshot

def ofList (entries : List (String × Float)) : Snapshot :=
  { values := entries }

def lookup (snap : Snapshot) (species : String) : Float :=
  match snap.values.find? (fun entry => entry.1 = species) with
  | some (_, value) => value
  | none => 0.0

end Snapshot

structure EvalResult where
  maxDrift : Float := 0.0
  violated? : Bool := false
  firstViolationIdx? : Option Nat := none
  deriving Repr

structure RuntimeConfig where
  linearBaselines : List (String × Float) := []

namespace RuntimeConfig

def lookup (cfg : RuntimeConfig) (name : String) : Float :=
  match cfg.linearBaselines.find? (fun p => p.1 = name) with
  | some (_, value) => value
  | none => 0.0

end RuntimeConfig

private def positivityCountsEval (species : List String) (snapshots : List Snapshot) :
    EvalResult :=
  let rec loop
      | _, [] => { maxDrift := 0.0, violated? := false, firstViolationIdx? := none }
      | idx, snap :: rest =>
          if species.all (fun s => snap.lookup s ≥ 0.0) then
            loop (idx + 1) rest
          else
            { violated? := true, firstViolationIdx? := some idx }
  loop 0 snapshots

private def positivityConcEval (species : List String) (tol : Float)
    (snapshots : List Snapshot) : EvalResult :=
  let rec loop
      | _, [] => { maxDrift := 0.0, violated? := false, firstViolationIdx? := none }
      | idx, snap :: rest =>
          if species.all (fun s => snap.lookup s ≥ -tol) then
            loop (idx + 1) rest
          else
            { violated? := true, firstViolationIdx? := some idx }
  loop 0 snapshots

-- Every finite binary64 value is an integer multiple of 2^-1074.
-- Extract the significand before scaling, so no float intermediate overflows.
private def units (x : Float) : Int :=
  let (m, e) := x.abs.frExp
  let sig := (m.scaleB 53).toUInt64.toNat
  let shift := e + 1021
  let n := if shift < 0 then sig >>> (-shift).toNat else sig <<< shift.toNat
  if x < 0 then -Int.ofNat n else Int.ofNat n

private def exactDrift (spec : IO.Checks.LinearInvariantSpec) (baseline : Float)
    (snap : Snapshot) : Option (Nat × Bool) := do
  if !baseline.isFinite || !spec.tolerance.value.isFinite || spec.tolerance.value < 0 then
    return ← none
  let mut total : Int := 0
  for (name, weight) in spec.weights do
    let (_, v) ← snap.values.find? (fun item => item.1 == name)
    if !v.isFinite then return ← none
    total := total + weight * units v
  let base := units baseline
  let drift := (total - base).natAbs
  let limit := (units spec.tolerance.value).natAbs
  let ok := match spec.tolerance.mode with
    | .absolute => decide (drift ≤ limit)
    | .relative => decide ((drift <<< 1074) ≤ base.natAbs * limit)
  return (drift, ok)

-- Approximate diagnostic only. The verdict never uses this conversion.
private def displayDrift (d : Nat) : Float :=
  let shift := d.log2 - 52
  (Float.ofInt (Int.ofNat (d >>> shift))).scaleB (Int.ofNat shift - 1074)

private def linearEval (spec : IO.Checks.LinearInvariantSpec) (baseline : Float)
    (snapshots : List Snapshot) : EvalResult :=
  let rec loop
      | _, [], maxDrift, first? => { maxDrift, violated? := first?.isSome, firstViolationIdx? := first? }
      | idx, snap :: rest, maxDrift, first? =>
          let (drift, within) := match exactDrift spec baseline snap with
            | some (d, ok) => (displayDrift d, ok)
            | none => (0.0, false)
          let maxDrift := if drift > maxDrift then drift else maxDrift
          let first? :=
            match first? with
            | some n => some n
            | none => if within then none else some idx
          loop (idx + 1) rest maxDrift first?
  loop 0 snapshots 0.0 none

def evaluate (cfg : RuntimeConfig) (check : IO.Checks.Check)
    (snapshots : List Snapshot) : EvalResult :=
  match check.normalize with
  -- Runtime expressions require biosim-eval. A standalone Lean caller must fail closed.
  | IO.Checks.Check.expression _ => { violated? := true }
  | IO.Checks.Check.positivityCounts spec =>
      positivityCountsEval spec.species snapshots
  | IO.Checks.Check.positivityConcentration spec =>
      positivityConcEval spec.species spec.tolerance snapshots
  | IO.Checks.Check.linearInvariant spec =>
      let baseline := match cfg.linearBaselines.find? (fun p => p.1 == spec.name) with
        | some (_, overrideValue) => overrideValue
        | none => spec.baseline
      linearEval spec baseline snapshots

end Checks
end Engine
end Biosim
