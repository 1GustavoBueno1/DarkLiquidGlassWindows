<#
.SYNOPSIS
  PoC 2.1.4 - ocupa todos os processadores logicos ate -Seconds ou ate ser encerrado. Usado por run-effects-cost.ps1.
  Prioridade normal: disputa a CPU com o app, como um programa pesado comum. Nao altera configuracoes.
#>
param([int]$Seconds = 300)
Add-Type -TypeDefinition @'
using System; using System.Diagnostics; using System.Threading;
public static class Load214 {
  public static void Run(int seconds) {
    Stopwatch sw = Stopwatch.StartNew(); Thread[] t = new Thread[Environment.ProcessorCount];
    for (int i = 0; i < t.Length; i++) { t[i] = new Thread(delegate () { double x = 1; while (sw.Elapsed.TotalSeconds < seconds) for (int k = 0; k < 100000; k++) x = Math.Sqrt(x + k); }); t[i].IsBackground = true; t[i].Start(); }
    foreach (Thread th in t) th.Join();
  }
}
'@
[Load214]::Run($Seconds)
