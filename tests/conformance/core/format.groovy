def attempt(String label, Closure action) {
    try {
        println "$label: [${action()}]"
    } catch (e) {
        println "$label: ${e.class.name}: ${e.message}"
    }
}

attempt('0') { String.format('%d', 42) }
attempt('1') { String.format('%5d|%-5d|%05d|%+d|%,d|% d|%(d|%(d', 42, 42, 42, 42, 1234567, 5, -5, 5) }
attempt('2') { String.format('%d %d %d %d %d', -7L, 12345678901234567890G, (byte) 5, (short) -3, -2147483648) }
attempt('3') { String.format('%x %X %o %x %08X %#o %#x %#X %#06x', 255, 255, 8, -1, 3000, 8, 255, 255L, 255) }
attempt('4') { String.format('%x %x %X %x %o %#x %08x', -1L, (byte) -1, (short) -2, -255G, 8G, -255G, -255G) }
attempt('5') { String.format('%(x|%+x| %x', -255G, 255G, 255G) }
attempt('6') { String.format('%s|%10s|%-10s|%.2s|%S|%s', 'hi', 'hi', 'hi', 'hello', 'hi', null) }
attempt('7') { String.format('%s %s %s %s', [1, 2], [a: 1], 3.5, [a: [b: [1, 'x']]]) }
attempt('8') { String.format('%s', 1..3) }
attempt('9') { String.format('%s', 'a'..'c') }
attempt('10') { def s = [1, 2] as Set; String.format('%s', s) }
attempt('11') { def n = 2; String.format('%s', "n=$n") }
attempt('12') { String.format('%s|%c|%c|%C', 'q' as char, 'q' as char, 65, 'x' as char) }
attempt('13') { String.format('%f|%.2f|%8.3f|%.0f|%.0f|%.2f|%.2f|%,.2f', 3.14159, 3.14159, 3.14159, 2.5, 3.5, 1.005, 2.345G, 1234567.891) }
attempt('14') { String.format('%f|%.2f|%8.3f|%.0f|%.0f|%.2f|%,.2f', 3.14159d, 3.14159d, 3.14159d, 2.5d, 3.5d, 1.005d, 1234567.891d) }
attempt('15') { String.format('%e|%.2e|%E|%g|%g', 12345.678d, 0.000123d, 1e10d, 0.0001234d, 123456789.0d) }
attempt('16') { String.format('%e|%.2e|%E|%g|%g', 12345.678, 0.000123, 1e10, 0.0001234, 123456789.0) }
attempt('17') { String.format('%b %b %b %B %.2b', true, null, 'x', false, true) }
attempt('18') { String.format('%h %H %h %h', 'hi', 'hi', null, 42) }
attempt('19') { String.format('%2$s %1$s', 'a', 'b') }
attempt('20') { String.format('%3$s %1$s %s %s %<s %2$s', 'a', 'b', 'c') }
attempt('21') { String.format('%s %<s', 'x') }
attempt('22') { String.format('%-8s|%6.2f|', 'pen', 1.5) }
attempt('23') { String.format('%.3s', null) }
attempt('24') { String.format('%5d|%5.2f|%c|%x|%-6s|', null, null, null, null, null) }
attempt('25') { String.format('%s %s', 'only') }
attempt('26') { String.format('%5d') }
attempt('27') { String.format('%2$s', 'a') }
attempt('28') { String.format('%-5s %,.2f', 'a') }
attempt('29') { String.format('%<s', 'a') }
attempt('30') { String.format('abc%') }
attempt('31') { String.format('%d', 'x') }
attempt('32') { String.format('%q', 1) }
attempt('33') { String.format('%.2f', 3) }
attempt('34') { String.format('%c', 'ab') }
attempt('35') { String.format('%c', 1.5) }
attempt('36') { String.format('%d', 1.5d) }
attempt('37') { String.format('%f', 1) }
attempt('38') { String.format('%d', true) }
attempt('39') { String.format('%f %e %5.1f %g %08.1f %(f %+f', Double.NaN, Double.POSITIVE_INFINITY, -1.0d/0, 0.0d, -1.0d/0, -1.0d/0, Double.NaN) }
attempt('40') { String.format('%g %g %.3g %G %g %g %.0g', 1.0, 100000.0, 1234.5, 1e-10, 999999.5, 0.0, 5.5) }
attempt('41') { String.format('%g %g %.3g %G %g %g %.0g %g', 1.0d, 100000.0d, 1234.5d, 1e-10d, 999999.5d, 0.0d, 5.5d, -0.0d) }
attempt('42') { String.format('%e %.0e %#.0e %e %e', 0.0, 15.0, 15.0, -9.9999999e-5, 0.000) }
attempt('43') { String.format('%e %.0e %#.0e %e %e', 0.0d, 15.0d, 15.0d, -9.9999999e-5d, 1e-300d) }
attempt('44') { String.format('%f %.1f %.3f %.20f %f', 1e20d, 0.05d, 2.0005d, 0.1d, 1e-7d) }
attempt('45') { String.format('%f %.1f %.3f %.20f %f', 1e20, 0.05, 2.0005, 0.1, 1e-7) }
attempt('46') { String.format('%07.2f %-7.2f| %(,.2f %+.1f % .1f %010d %(d', -3.14159, 2.5, -1234.5, 0.0, 2.0, -42, 5) }
attempt('47') { String.format('%,d %,d %,f %,010d %,.0f %,d', 999, -1234, 1234567.0d, 1234, 1e6d, 12345678901234567890G) }
attempt('48') { String.format('%f %.2f %e %g', 1.1f, 0.125f, 3.3f, 0.1f) }
attempt('49') { String.format('%#.0f %#.0f %#e', 3.0d, 3, 5.0d) }
attempt('50') { String.format('%f %f', -0.0d, -0.0) }
attempt('51') { String.format('%.1f %.1f %.1f %.1f', 0.25d, 0.35d, 0.45d, 0.95d) }
attempt('52') { String.format('%.2f %.2f %.15f %.17f', 1.255d, 0.125d, 0.1d + 0.2d, 0.1d + 0.2d) }
attempt('53') { String.format('%10.4e|%-12.2E|%012.3e', 1234.5d, 0.00456d, -98.7d) }
attempt('54') { String.format('%S %B %X %E %G', [a: 'b'], false, 'x'.hashCode(), 1.5, 2.5) }
attempt('55') { String.format('%s', new Object() { String toString() { 'custom' } }) }
attempt('56') { sprintf('%s-%s', [1, 2]) }
attempt('57') { sprintf('%s', [1, 2]) }
attempt('58') { sprintf('%s', 'x') }
attempt('59') { sprintf('%s', null) }
attempt('60') { sprintf('plain') }
attempt('61') { sprintf('%03d|%s', 7, 'a') }
attempt('62') { sprintf('%s', 1..3) }
attempt('63') { sprintf("%s=${1 + 1}", 'g') }
attempt('64') { String.format('%s', [1, 2]) }
attempt('65') { String.format('no args') }
attempt('lines') { String.format('%%|%n|%5%|%-5%|') }
