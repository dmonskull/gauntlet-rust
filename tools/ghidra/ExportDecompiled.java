// Writes every function's decompiled C, in address order, to the file
// named by the script's first argument. Run by tools/decompile.sh after
// Ghidra's auto-analysis.
// @category GDL
import ghidra.app.decompiler.DecompInterface;
import ghidra.app.decompiler.DecompileResults;
import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.Function;
import java.io.PrintWriter;

public class ExportDecompiled extends GhidraScript {
    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        String out = args.length > 0 ? args[0] : currentProgram.getName() + ".c";
        DecompInterface d = new DecompInterface();
        d.openProgram(currentProgram);
        int n = 0, failed = 0;
        try (PrintWriter w = new PrintWriter(out, "UTF-8")) {
            for (Function f : currentProgram.getFunctionManager().getFunctions(true)) {
                if (monitor.isCancelled()) break;
                DecompileResults r = d.decompileFunction(f, 60, monitor);
                w.println("// " + f.getEntryPoint() + " " + f.getName());
                if (r != null && r.decompileCompleted()) {
                    w.println(r.getDecompiledFunction().getC());
                } else {
                    w.println("// (decompile failed)\n");
                    failed++;
                }
                n++;
            }
        }
        d.dispose();
        println("ExportDecompiled: " + n + " functions, " + failed + " failed -> " + out);
    }
}
