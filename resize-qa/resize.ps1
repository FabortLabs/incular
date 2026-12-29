param($exe,$out,$mode="jump")
Add-Type @'
using System;using System.Runtime.InteropServices;public class W{public delegate bool E(IntPtr h,IntPtr l);
[DllImport("user32.dll")]static extern bool EnumWindows(E e,IntPtr l);[DllImport("user32.dll")]static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);[DllImport("user32.dll")]static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")]static extern IntPtr GetWindowLongPtrW(IntPtr h,int i);[DllImport("user32.dll")]public static extern IntPtr SetWindowLongPtrW(IntPtr h,int i,IntPtr v);
[DllImport("user32.dll")]public static extern bool SetWindowPos(IntPtr h,IntPtr a,int x,int y,int w,int t,uint f);[DllImport("user32.dll")]public static extern bool PostMessageW(IntPtr h,uint m,IntPtr w,IntPtr l);[DllImport("user32.dll")]public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
[DllImport("user32.dll",CharSet=CharSet.Unicode)]static extern int GetWindowTextW(IntPtr h,System.Text.StringBuilder b,int n);public struct P{public int X,Y;}[DllImport("user32.dll")]public static extern IntPtr WindowFromPoint(P p);public struct R{public int L,T,Rt,B;}[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);
public static IntPtr Find(uint id){IntPtr f=IntPtr.Zero;EnumWindows((h,l)=>{uint p;GetWindowThreadProcessId(h,out p);var b=new System.Text.StringBuilder(99);GetWindowTextW(h,b,99);if(p==id&&IsWindowVisible(h)&&b.ToString().StartsWith("resize_")){f=h;return false;}return true;},IntPtr.Zero);return f;}}
'@
[void][W]::SetProcessDpiAwarenessContext([IntPtr]-4)
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
$f=New-Object Windows.Forms.Form;$f.FormBorderStyle='None';$f.StartPosition='Manual';$f.BackColor=[Drawing.Color]::Lime;$f.ShowInTaskbar=$false;$f.TopMost=$true;$f.Bounds=New-Object Drawing.Rectangle 100,100,700,400;$f.Show()
function Wait($ms){$e=(Get-Date).AddMilliseconds($ms);while((Get-Date) -lt $e){[Windows.Forms.Application]::DoEvents();Start-Sleep -Milliseconds 2}}
$p=Start-Process $exe -PassThru;$h=[IntPtr]::Zero;$n=0;while($h -eq [IntPtr]::Zero -and $n++ -lt 100){Wait 100;$h=[W]::Find($p.Id)}
if ($h -eq [IntPtr]::Zero) {
  if (-not $p.HasExited) { $p.Kill() }
  $f.Close()
  throw "resize window did not appear"
}
Wait 1000
# A borderless popup, so the window is exactly what the app draws.
[void][W]::SetWindowLongPtrW($h,-16,[IntPtr]0x90000000L)
[void][W]::SetWindowPos($h,[IntPtr]-1,300,350,300,100,0x30);Wait 800
function On($x,$y,$w){$q=New-Object W+P;$q.X=$x;$q.Y=$y;$t=[W]::WindowFromPoint($q);$t -eq $w}
[void][W]::SetWindowPos($f.Handle,[IntPtr]-1,0,0,0,0,0x13);[void][W]::SetWindowPos($h,[IntPtr]-1,0,0,0,0,0x13);Wait 300
$r=New-Object W+R;[void][W]::GetWindowRect($h,[ref]$r)
if(-not ((On 110 110 $f.Handle) -and (On 790 490 $f.Handle)) -or $r.Rt-$r.L -ne 300){"not filmed: covered, or window is $($r.Rt-$r.L)x$($r.B-$r.T)";[void][W]::PostMessageW($h,0x10,0,0);if(-not $p.WaitForExit(4000)){$p.Kill()};$f.Close();exit}
$ff=Start-Process ffmpeg -ArgumentList "-hide_banner -loglevel error -y -f gdigrab -framerate 60 -draw_mouse 0 -offset_x 100 -offset_y 100 -video_size 700x400 -i desktop -t 8 -c:v ffv1 `"$out`"" -NoNewWindow -PassThru
Wait 700
if ($ff.HasExited) {throw "ffmpeg stopped early"}
switch($mode){
'jump'{foreach($i in 1..24){if($i%2){[void][W]::SetWindowPos($h,[IntPtr]-1,150,150,600,300,0x10)}else{[void][W]::SetWindowPos($h,[IntPtr]-1,300,350,300,100,0x10)};Wait 250}}
'corner'{[void][W]::SetWindowPos($h,[IntPtr]-1,150,150,300,100,0x10);Wait 250;foreach($i in 1..24){if($i%2){[void][W]::SetWindowPos($h,[IntPtr]-1,150,150,600,300,0x10)}else{[void][W]::SetWindowPos($h,[IntPtr]-1,150,150,300,100,0x10)};Wait 240}}
'drag'{$c=[Diagnostics.Stopwatch]::StartNew();while($c.ElapsedMilliseconds -lt 6000){$k=[math]::Abs((($c.ElapsedMilliseconds/1000.0)%2)-1);$n++;[void][W]::SetWindowPos($h,[IntPtr]-1,150,150,[int](300+300*$k),[int](100+200*$k),0x10);[Windows.Forms.Application]::DoEvents();Start-Sleep -Milliseconds 5}}
}
[void]$ff.WaitForExit(6000);[void][W]::PostMessageW($h,0x10,0,0);if(-not $p.WaitForExit(4000)){$p.Kill()};$f.Close()
