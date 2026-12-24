import Biosim.CLI.Runtime
import Biosim.CLI.ImportCommand
import Biosim.CLI.Profile

open System

structure CheckOptions where
  pretty : Bool := true
  snapshotOut? : Option FilePath := none

private def parseCheckOptions : List String → Except String CheckOptions
  | [] => Except.ok {}
  | "--compact" :: rest =>
      do let opts ← parseCheckOptions rest
         pure { opts with pretty := false }
  | "--snapshot-out" :: path :: rest =>
      do let opts ← parseCheckOptions rest
         pure { opts with snapshotOut? := some (FilePath.mk path) }
  | flag :: _ => Except.error s!"Unknown check option '{flag}'"

def runCli (args : List String) : IO UInt32 := do
  let buildId := (← IO.getEnv "VERIBIOTA_BUILD_ID").getD "dev"
  let ver := (← IO.getEnv "VERIBIOTA_VERSION").getD toolkitVersion
  match args with
  | "check" :: "alignment" :: "global_affine_v1" :: input :: rest =>
      match parseCheckOptions rest with
      | Except.ok opts =>
          Biosim.CLI.Profile.runGlobalAffineProfile (FilePath.mk input) opts.pretty ver buildId opts.snapshotOut?
      | Except.error msg => do
          IO.eprintln msg
          pure 1
  | "check" :: "edit" :: "edit_script_v1" :: input :: rest =>
      match parseCheckOptions rest with
      | Except.ok opts =>
          Biosim.CLI.Profile.runEditScriptProfile (FilePath.mk input) opts.pretty ver buildId opts.snapshotOut?
      | Except.error msg => do
          IO.eprintln msg
          pure 1
  | "check" :: "edit" :: "edit_script_normal_form_v1" :: input :: rest =>
      match parseCheckOptions rest with
      | Except.ok opts =>
          Biosim.CLI.Profile.runEditScriptNormalFormProfile (FilePath.mk input) opts.pretty ver buildId opts.snapshotOut?
      | Except.error msg => do
          IO.eprintln msg
          pure 1
  | "check" :: "prime" :: "prime_edit_plan_v1" :: input :: rest =>
      match parseCheckOptions rest with
      | Except.ok opts =>
          Biosim.CLI.Profile.runPrimeEditPlanProfile (FilePath.mk input) opts.pretty ver buildId opts.snapshotOut?
      | Except.error msg => do
          IO.eprintln msg
          pure 1
  | "check" :: "hmm" :: "pair_hmm_bridge_v1" :: input :: rest =>
      match parseCheckOptions rest with
      | Except.ok opts =>
          Biosim.CLI.Profile.runPairHMMBridgeProfile (FilePath.mk input) opts.pretty ver buildId opts.snapshotOut?
      | Except.error msg => do
          IO.eprintln msg
          pure 1
  | "check" :: "vcf" :: "vcf_normalization_v1" :: input :: rest =>
      match parseCheckOptions rest with
      | Except.ok opts =>
          Biosim.CLI.Profile.runVcfNormalizationProfile (FilePath.mk input) opts.pretty ver buildId opts.snapshotOut?
      | Except.error msg => do
          IO.eprintln msg
          pure 1
  | "import" :: rest => importCommand rest
  | _ => runRuntime args

unsafe def main (cliArgs : List String) : IO Unit := do
  exitWithStatus (← runCli (← argsFromEnv cliArgs))
