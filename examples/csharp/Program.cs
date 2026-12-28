using System;
using System.Diagnostics;
using System.Text;
using System.Text.Json;

var options = new ProcessStartInfo(args[0]) {
    UseShellExecute = false, RedirectStandardOutput = true,
    StandardOutputEncoding = Encoding.UTF8,
    ArgumentList = {"get", "/me?$select=id", "--non-interactive", "--timeout", "30"}
};
using var command = Process.Start(options)!;
var text = await command.StandardOutput.ReadToEndAsync();
await command.WaitForExitAsync();
if (command.ExitCode != 0) return command.ExitCode;
using var data = JsonDocument.Parse(text);
Console.WriteLine(data.RootElement.GetProperty("id").GetString());
return 0;
