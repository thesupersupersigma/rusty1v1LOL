// Usage: dotnet run --project <a net8 project that compiles this file> -- <ManagedDir> <outDir> <Assembly>...
// Decompiles each <ManagedDir>/<Assembly>.dll into <outDir>/<Assembly>/ as a C# project, as ILSpy 11.2's "Save Code"
// did for ignored/decompiled/ (= ilspycmd -p --nested-directories). Reads metadata only; no game code is executed.
using ICSharpCode.Decompiler;
using ICSharpCode.Decompiler.CSharp;
using ICSharpCode.Decompiler.CSharp.ProjectDecompiler;
using ICSharpCode.Decompiler.Metadata;

var dir = args[0];
var outDir = args[1];
foreach (var name in args.Skip(2)) {
    var file = Path.Combine(dir, name + ".dll");
    var module = new PEFile(file);
    var resolver = new UniversalAssemblyResolver(file, false, module.Metadata.DetectTargetFrameworkId());
    var settings = new DecompilerSettings(LanguageVersion.Latest) {
        ThrowOnAssemblyResolveErrors = false,
        UseSdkStyleProjectFormat = WholeProjectDecompiler.CanUseSdkStyleProjectFormat(module),
        UseNestedDirectoriesForNamespaces = true,
    };
    var target = Path.Combine(outDir, name);
    Directory.CreateDirectory(target);
    using var writer = new StreamWriter(Path.Combine(target, name + ".csproj"));
    new WholeProjectDecompiler(settings, resolver, null, resolver, null).DecompileProject(module, target, writer);
    Console.WriteLine($"{name} -> {target}");
}
