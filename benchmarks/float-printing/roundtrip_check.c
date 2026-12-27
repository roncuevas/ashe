#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <math.h>
static uint64_t bits(double x){uint64_t b;memcpy(&b,&x,8);return b;}
static int digits_of(const char*s){int n=0;for(const char*p=s;*p&&*p!='E'&&*p!='e';p++) if(*p>='0'&&*p<='9'){ if(n||*p!='0') n++; } return n?n:1;}
int main(void){
  FILE*in=fopen("doubles.bin","rb"); FILE*ry=fopen("ryu.txt","r");
  double x; char line[64]; long n=0, rt_bad=0, nonmin=0, notclosest=0, zero_bad=0;
  while(fread(&x,8,1,in)==1 && fgets(line,64,ry)){
    line[strcspn(line,"\n")]=0; n++;
    if(bits(strtod(line,NULL))!=bits(x)){ if(!(x==0 && strtod(line,NULL)==0)) rt_bad++; }
    if(x==0){ continue; }
    int d=digits_of(line);
    if(d>1){ char buf[64]; snprintf(buf,64,"%.*e",d-2,x); if(bits(strtod(buf,NULL))==bits(x)) nonmin++; }
    char ref[64]; snprintf(ref,64,"%.*e",d-1,x);
    if(strtod(ref,NULL)!=strtod(line,NULL)) notclosest++;
  }
  printf("values=%ld round_trip_bit_failures=%ld shorter_round_trips=%ld not_nearest_correctly_rounded=%ld\n",n,rt_bad,nonmin,notclosest);
  return 0; }
