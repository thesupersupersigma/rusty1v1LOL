// Usage: dotnet run list_types.cs -- <ManagedDir> <out.csv>
// Dumps every type (assembly,namespace,name,kind,basetype) from the managed assemblies using System.Reflection.Metadata. No code is executed.
using System.Reflection.Metadata;
using System.Reflection.PortableExecutable;
using System.Text;

var dir = args[0]; var outp = args[1];
var sb = new StringBuilder("assembly,namespace,name,kind,base\n");
foreach (var f in Directory.GetFiles(dir, "*.dll").OrderBy(x => x)) {
    try {
        using var fs = File.OpenRead(f);
        using var pe = new PEReader(fs);
        if (!pe.HasMetadata) continue;
        var md = pe.GetMetadataReader();
        if (!md.IsAssembly) continue;
        string asm = Path.GetFileNameWithoutExtension(f);
        foreach (var h in md.TypeDefinitions) {
            var t = md.GetTypeDefinition(h);
            string ns = md.GetString(t.Namespace), name = md.GetString(t.Name);
            if (name == "<Module>") continue;
            var decl = t.GetDeclaringType();
            if (!decl.IsNil) { var d = md.GetTypeDefinition(decl); name = md.GetString(d.Name) + "/" + name; ns = md.GetString(d.Namespace); }
            string kind = (t.Attributes & System.Reflection.TypeAttributes.Interface) != 0 ? "interface" : "class";
            string bt = "";
            if (!t.BaseType.IsNil) {
                if (t.BaseType.Kind == HandleKind.TypeReference) { var r = md.GetTypeReference((TypeReferenceHandle)t.BaseType); bt = md.GetString(r.Namespace) + "." + md.GetString(r.Name); }
                else if (t.BaseType.Kind == HandleKind.TypeDefinition) { var r = md.GetTypeDefinition((TypeDefinitionHandle)t.BaseType); bt = md.GetString(r.Namespace) + "." + md.GetString(r.Name); }
                else bt = "(spec)";
            }
            sb.Append($"{asm},{ns},\"{name}\",{kind},{bt}\n");
        }
    } catch (Exception e) { Console.Error.WriteLine($"skip {f}: {e.Message}"); }
}
File.WriteAllText(outp, sb.ToString());
Console.WriteLine("done");
