param($exe,$out,$mode="jump")
Add-Type @'
using System;using System.Runtime.InteropServices;public class W{public delegate bool E(IntPtr h,IntPtr l);
[DllImport("user32.dll")]static extern bool EnumWindows(E e,IntPtr l);[DllImport("user32.dll")]static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);[DllImport("user32.dll")]static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")]static extern IntPtr GetWindowLongPtrW(IntPtr h,int i);[DllImport("user32.dll")]public static extern IntPtr SetWindowLongPtrW(IntPtr h,int i,IntPtr v);
[DllImport("user32.dll")]public static extern bool SetWindowPos(IntPtr h,IntPtr a,int x,int y,int w,int t,uint f);[DllImport("user32.dll")]public static extern bool PostMessageW(IntPtr h,uint m,IntPtr w,IntPtr l);[DllImport("user32.dll")]public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
[DllImport("user32.dll",CharSet=CharSet.Unicode)]static extern int GetWindowTextW(IntPtr h,System.Text.StringBuilder b,int n);public struct P{public int X,Y;}[DllImport("user32.dll")]public static extern IntPtr WindowFromPoint(P p);public struct R{public int L,T,Rt,B;}[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);
public static IntPtr Find(uint id){IntPtr f=IntPtr.Zero;EnumWindows((h,l)=>{uint p;GetWindowThreadProcessId(h,out p);var b=new System.Text.StringBuilder(99);GetWindowTextW(h,b,99);if(p==id&&IsWindowVisible(h)&&b.ToString().StartsWith("resize_")){f=h;return false;}return true;},IntPtr.Zero);return f;}}
'@
Add-Type @'
using System;using System.Diagnostics;using System.IO;using System.Runtime.InteropServices;using System.Threading;
// Films a part of the desktop at a fixed rate, as ffmpeg's gdigrab does with
// the same BitBlt. gdigrab sleeps on the default 15.6 ms timer: whenever the
// 16.7 ms frame interval just misses a tick it sleeps two, and the whole film
// runs at 32 instead of 60 frames a second. This asks for a 1 ms timer.
public class Film{
[DllImport("winmm.dll")]static extern uint timeBeginPeriod(uint p);[DllImport("winmm.dll")]static extern uint timeEndPeriod(uint p);
[DllImport("user32.dll")]static extern IntPtr GetDC(IntPtr h);[DllImport("user32.dll")]static extern int ReleaseDC(IntPtr h,IntPtr d);
[DllImport("gdi32.dll")]static extern IntPtr CreateCompatibleDC(IntPtr d);[DllImport("gdi32.dll")]static extern bool DeleteDC(IntPtr d);
[DllImport("gdi32.dll")]static extern IntPtr SelectObject(IntPtr d,IntPtr o);[DllImport("gdi32.dll")]static extern bool DeleteObject(IntPtr o);
[DllImport("gdi32.dll")]static extern bool BitBlt(IntPtr d,int x,int y,int w,int h,IntPtr s,int sx,int sy,uint op);
[DllImport("gdi32.dll")]static extern IntPtr CreateDIBSection(IntPtr d,ref Info i,uint u,out IntPtr bits,IntPtr s,uint o);
[StructLayout(LayoutKind.Sequential)]struct Info{public int Size,Width,Height;public short Planes,Bits;public int Compression,Image,X,Y,Used,Important,Colors;}
readonly int x,y,w,h,rate;readonly byte[][] frames;readonly double[] times;Thread thread;Exception error;
public Film(int x,int y,int w,int h,int rate,int count){this.x=x;this.y=y;this.w=w;this.h=h;this.rate=rate;times=new double[count];frames=new byte[count][];for(int i=0;i<count;i++){frames[i]=new byte[w*h*4];Array.Fill(frames[i],(byte)1);}}
public void Start(){thread=new Thread(()=>{try{Run();}catch(Exception e){error=e;}});thread.Priority=ThreadPriority.Highest;thread.Start();}
void Run(){timeBeginPeriod(1);IntPtr screen=GetDC(IntPtr.Zero),memory=CreateCompatibleDC(screen),bits;
var info=new Info{Size=40,Width=w,Height=-h,Planes=1,Bits=32};IntPtr dib=CreateDIBSection(screen,ref info,0,out bits,IntPtr.Zero,0);IntPtr old=SelectObject(memory,dib);
var clock=Stopwatch.StartNew();
for(int i=0;i<frames.Length;i++){double due=i*1000.0/rate;double left;while((left=due-clock.Elapsed.TotalMilliseconds)>0){if(left>2)Thread.Sleep(1);else Thread.SpinWait(50);}
times[i]=clock.Elapsed.TotalMilliseconds;
if(!BitBlt(memory,0,0,w,h,screen,x,y,0x40CC0020))throw new Exception("BitBlt failed");
Marshal.Copy(bits,frames[i],0,frames[i].Length);}
SelectObject(memory,old);DeleteObject(dib);DeleteDC(memory);ReleaseDC(IntPtr.Zero,screen);timeEndPeriod(1);}
public void Save(string path){thread.Join();if(error!=null)throw error;
using(var f=File.Create(path)){foreach(double t in times)f.Write(BitConverter.GetBytes(t),0,8);foreach(var b in frames)f.Write(b,0,b.Length);}}}
'@
[void][W]::SetProcessDpiAwarenessContext([IntPtr]-4)
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
$f=New-Object Windows.Forms.Form;$f.FormBorderStyle='None';$f.StartPosition='Manual';$f.BackColor=[Drawing.Color]::Lime;$f.ShowInTaskbar=$false;$f.TopMost=$true;$f.Bounds=New-Object Drawing.Rectangle 100,100,700,400;$f.Show()
function Wait($ms){$e=(Get-Date).AddMilliseconds($ms);while((Get-Date) -lt $e){[Windows.Forms.Application]::DoEvents();Start-Sleep -Milliseconds 2}}
$p=Start-Process $exe -PassThru -RedirectStandardError "$out.log";$h=[IntPtr]::Zero;$n=0;while($h -eq [IntPtr]::Zero -and $n++ -lt 100){Wait 100;$h=[W]::Find($p.Id)}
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
$film=[Film]::new(100,100,700,400,60,480)
$film.Start()
Wait 700
switch($mode){
'jump'{foreach($i in 1..24){if($i%2){[void][W]::SetWindowPos($h,[IntPtr]-1,150,150,600,300,0x10)}else{[void][W]::SetWindowPos($h,[IntPtr]-1,300,350,300,100,0x10)};Wait 250}}
'corner'{[void][W]::SetWindowPos($h,[IntPtr]-1,150,150,300,100,0x10);Wait 250;foreach($i in 1..24){if($i%2){[void][W]::SetWindowPos($h,[IntPtr]-1,150,150,600,300,0x10)}else{[void][W]::SetWindowPos($h,[IntPtr]-1,150,150,300,100,0x10)};Wait 240}}
'drag'{$c=[Diagnostics.Stopwatch]::StartNew();while($c.ElapsedMilliseconds -lt 6000){$k=[math]::Abs((($c.ElapsedMilliseconds/1000.0)%2)-1);$n++;[void][W]::SetWindowPos($h,[IntPtr]-1,150,150,[int](300+300*$k),[int](100+200*$k),0x10);[Windows.Forms.Application]::DoEvents();Start-Sleep -Milliseconds 5}}
}
$film.Save($out);[void][W]::PostMessageW($h,0x10,0,0);if(-not $p.WaitForExit(4000)){$p.Kill()};$f.Close()
