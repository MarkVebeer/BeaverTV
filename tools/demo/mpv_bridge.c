// A stand-in for mpv.exe under Wine: makes the pipe that the app wants, and
// carries it over TCP to a real mpv (mpv_host.py).
#include <winsock2.h>
#include <windows.h>
#include <stdio.h>
#include <string.h>
static HANDLE p; static SOCKET s;
static DWORD WINAPI up(void*x){ char b[65536]; for(;;){ OVERLAPPED o={0}; DWORD n=0; o.hEvent=CreateEvent(0,1,0,0);
 if(!ReadFile(p,b,sizeof b,0,&o)&&GetLastError()!=ERROR_IO_PENDING) break; if(!GetOverlappedResult(p,&o,&n,1)||!n) break; CloseHandle(o.hEvent); send(s,b,n,0);} ExitProcess(0);}
int main(int c,char**v){ WSADATA w; WSAStartup(0x202,&w); char*pipe=0; 
 struct sockaddr_in a={0}; a.sin_family=AF_INET; a.sin_port=htons(18097); a.sin_addr.s_addr=htonl(INADDR_LOOPBACK);
 for(int i=1;i<c;i++) if(!strncmp(v[i],"--input-ipc-server=",19)) pipe=v[i]+19;
 if(!pipe) return 0;
 s=WSASocket(AF_INET,SOCK_STREAM,0,0,0,WSA_FLAG_OVERLAPPED);
 if(connect(s,(void*)&a,sizeof a)) return 3;
 for(int i=1;i<c;i++){ send(s,v[i],strlen(v[i]),0); send(s,"\n",1,0);} send(s,"\n",1,0);
 char r; if(recv(s,&r,1,0)!=1) return 4;
 p=CreateNamedPipeA(pipe,PIPE_ACCESS_DUPLEX|FILE_FLAG_OVERLAPPED,0,4,65536,65536,0,0); if(p==INVALID_HANDLE_VALUE) return 5;
 OVERLAPPED o={0}; o.hEvent=CreateEvent(0,1,0,0); ConnectNamedPipe(p,&o); WaitForSingleObject(o.hEvent,20000);
 CreateThread(0,0,up,0,0,0); char b[65536]; int n; while((n=recv(s,b,sizeof b,0))>0){ OVERLAPPED q={0}; DWORD d; q.hEvent=CreateEvent(0,1,0,0); if(!WriteFile(p,b,n,0,&q)&&GetLastError()!=ERROR_IO_PENDING) break; GetOverlappedResult(p,&q,&d,1); CloseHandle(q.hEvent);} return 0;}
