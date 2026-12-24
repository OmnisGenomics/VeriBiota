import Lake
open Lake DSL

package «veribiota-tools» where
  buildDir := ".lake/tools"
  manifestFile := some ".lake/tools-manifest.json"
  moreLeanArgs := #["-DwarningAsError=true"]

lean_lib Biosim

@[default_target]
lean_exe «veribiota-runtime» where
  root := `RuntimeMain

@[default_target]
lean_exe «veribiota-import» where
  root := `ImportMain
