#include <assert.h>
#include <stdio.h>
#include <xmmintrin.h>
#include "veribiota_checks.h"
int main(void) {
    const char *spec = "{\"modelHash\":\"test\",\"species\":[\"X\",\"Y\"],\"checks\":["
        "{\"type\":\"expression\",\"formula\":\"(X-Y)^2 <= 1\"},"
        "{\"type\":\"expression\",\"formula\":\"X-Y <= 1\"}]}";
    double rows[][2]={{1,0x1p-1074},{1,-0x1p-1074},{1,0},{-1,0x1p-1074},{-1,-0x1p-1074}};
    unsigned char want[]={0,2,0,2,0},status[5];
    unsigned saved=_mm_getcsr();
    assert(veribiota_checks_init(NULL,spec,0)==0);
    for(unsigned i=0;i<16;i++) {
        unsigned control=0x1f80u|((i&3)<<13)|((i&4)<<13)|((i&8)<<3);
        _mm_setcsr(control);
        assert(veribiota_checks_batch(rows,5,2,0,status)==0);
        _mm_setcsr(saved);
        for(unsigned j=0;j<5;j++) assert(status[j]==want[j]);
    }
    veribiota_checks_free();
    puts("80 mode/row checks passed");
}
