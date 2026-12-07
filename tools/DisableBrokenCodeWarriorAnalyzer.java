// GameCubeLoader's CodeWarrior demangler can fail with current Ghidra builds.
// ApplySymbols provides the original map names before analysis.

import ghidra.app.script.GhidraScript;

public class DisableBrokenCodeWarriorAnalyzer extends GhidraScript {
    @Override
    protected void run() throws Exception {
        String option = "Demangle CodeWarrior";
        if (getCurrentAnalysisOptionsAndValues(currentProgram).containsKey(option)) {
            setAnalysisOption(currentProgram, option, "false");
        }
    }
}
