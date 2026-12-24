import Biosim.IO.Importer

open Lean System
open Biosim.IO (SignatureMode)

structure ImportConfig where
  input? : Option FilePath := none
  outDir : FilePath := "artifacts"
  emitConfirmed : Bool := false
  pretty : Bool := true
  sigMode? : Option SignatureMode := none
  signKey? : Option FilePath := none
  signKid? : Option String := none
  deriving Inhabited

def importUsage : String :=
  String.intercalate "\n"
    [ "Model import usage:"
    , "  veribiota import --in MODEL.json --emit-model [--out DIR] [--compact]"
    , "    --emit-all is an alias. Imports never certify or sign."
    ]

partial def parseImportArgsAux :
    ImportConfig → List String → Except String ImportConfig
  | cfg, [] =>
      match cfg.input? with
      | some _ => Except.ok cfg
      | none => Except.error "Missing model input (--in PATH)"
  | cfg, "--in" :: path :: rest =>
      parseImportArgsAux { cfg with input? := some (FilePath.mk path) } rest
  | _, "--in" :: [] =>
      Except.error "Missing value after --in"
  | cfg, "--emit-all" :: rest =>
      parseImportArgsAux { cfg with emitConfirmed := true } rest
  | cfg, "--emit-model" :: rest =>
      parseImportArgsAux { cfg with emitConfirmed := true } rest
  | cfg, "--out" :: dir :: rest =>
      parseImportArgsAux { cfg with outDir := FilePath.mk dir } rest
  | _, "--out" :: [] =>
      Except.error "Missing path after --out"
  | cfg, "--compact" :: rest =>
      parseImportArgsAux { cfg with pretty := false } rest
  | cfg, "--sig-mode" :: mode :: rest =>
      match SignatureMode.ofString? mode with
      | some sig => parseImportArgsAux { cfg with sigMode? := some sig } rest
      | none => Except.error s!"Unknown signature mode '{mode}'"
  | _, "--sig-mode" :: [] =>
      Except.error "Missing value after --sig-mode"
  | cfg, "--sign-key" :: path :: rest =>
      parseImportArgsAux { cfg with signKey? := some (FilePath.mk path) } rest
  | _, "--sign-key" :: [] =>
      Except.error "Missing path after --sign-key"
  | cfg, "--sign-kid" :: kid :: rest =>
      if kid.trim.isEmpty then
        Except.error "--sign-kid value cannot be empty"
      else
        parseImportArgsAux { cfg with signKid? := some kid } rest
  | _, "--sign-kid" :: [] =>
      Except.error "Missing value after --sign-kid"
  | cfg, arg :: rest =>
      if cfg.input?.isNone && !arg.startsWith "-" then
        parseImportArgsAux { cfg with input? := some (FilePath.mk arg) } rest
      else
        Except.error s!"Unknown import option '{arg}'"

def parseImportArgs (args : List String) : Except String ImportConfig :=
  parseImportArgsAux {} args


private def safeId (s : String) : Bool :=
  !s.isEmpty && s != "." && s != ".." &&
    s.data.all (fun c => c.isAlphanum || c == '-' || c == '_' || c == '.')

def runImport (cfg : ImportConfig) : IO UInt32 := do
  if !cfg.emitConfirmed then
    IO.eprintln importUsage
    return 1
  let some input := cfg.input? | return 1
  let envMode := (← IO.getEnv "VERIBIOTA_SIG_MODE").getD "unsigned"
  if cfg.signKey?.isSome || cfg.signKid?.isSome ||
      (cfg.sigMode?.getD SignatureMode.unsigned).requiresSignature ||
      (cfg.sigMode?.isNone && envMode != "unsigned") then
    IO.eprintln "Model import cannot issue signed evidence."
    return 1
  let spec ← Biosim.IO.Importer.fromFile input
  match Biosim.IO.Importer.validate spec with
  | .error msg =>
      IO.eprintln msg
      return 1
  | .ok _ => pure ()
  if !safeId spec.id || spec.species.any (fun s => s.trim.isEmpty) ||
      spec.species.eraseDups.length != spec.species.length then
    IO.eprintln "Expected a safe model id and distinct nonempty species."
    return 1
  let file := spec.id ++ ".json"
  for kind in ["checks", "certificates"] do
    if ← (cfg.outDir / kind / file).pathExists then
      IO.eprintln "Existing evidence for this id. Use a separate output directory."
      return 1
  let modelPath := cfg.outDir / "models" / file
  let receiptPath := cfg.outDir / "imports" / file
  let doc ← Biosim.IO.Model.save modelPath spec cfg.pretty
  let digest ← Biosim.IO.sha256Hex modelPath
  let receipt := Json.mkObj [
    ("schema", .str "veribiota.import.v1"),
    ("modelId", .str spec.id), ("modelHash", .str doc.hash),
    ("modelFileDigest", .str ("sha256:" ++ digest)),
    ("validation", .str "structure-only"),
    ("certified", .bool false), ("theoremIds", .arr #[])]
  discard <| Biosim.IO.writeFileWithSha receiptPath ((receipt.compress ++ "\n").toUTF8)
  IO.println s!"Imported {modelPath}. Structural receipt {receiptPath}. No certificate or checks issued."
  return 0

def importCommand (args : List String) : IO UInt32 := do
  match parseImportArgs args with
  | .error msg =>
      IO.eprintln msg
      IO.eprintln importUsage
      return 1
  | .ok cfg => runImport cfg
