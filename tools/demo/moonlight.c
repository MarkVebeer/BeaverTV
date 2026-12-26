// A stand-in for Moonlight.exe that only knows "list".
#include <stdio.h>
#include <string.h>
int main(int c,char**v){ if(c>1&&!strcmp(v[1],"list")){ const char*n[]={"Desktop","Ember Valley Racing","Far Shore","Harbour Tycoon","Night Orchard","Star Freight"}; puts("Name, ID, HDR Support, App Collection Game, Hidden, Direct Launch, Boxart URL"); for(int i=0;i<6;i++) printf("\"%s\",%d,false,false,false,false,\"x\"\n",n[i],i+1);} return 0;}
