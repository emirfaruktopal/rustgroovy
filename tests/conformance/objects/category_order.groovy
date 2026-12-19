class A1 { static String getMinutes(Integer self) { "A" }; static String m(Integer self) { "mA" } }
class B1 { static String getMinutes(Integer self) { "B" }; static String m(Integer self) { "mB" } }
class C1 { static String getHours(Integer self) { "C" } }
use(A1) { use(B1) { println "prop ${2.minutes} method ${2.m()} getter ${2.getMinutes()}" } }
use(A1) { println 2.minutes; use(B1) { println 2.minutes } }
use(A1) { use(B1) { println 2.minutes }; println 2.minutes }
use(B1) { use(A1) { println 2.minutes } }
use(A1, B1) { println 2.minutes }
use(A1) { use(C1) { println 2.minutes } ; use(B1) { println 2.minutes } }
use(C1) { use(A1) { use(B1) { println 2.minutes } } }
use(A1) { use(B1) { println 3.minutes } }
def f = { use(B1) { println 2.minutes } }
use(A1) { f() }
use(A1) { 2.minutes; use(B1) { println 2.minutes } }
use(A1) { use(B1) { println 2.minutes; println 2.minutes } }
class Box { def items = [] }
class SA { static void setLabel(Box self, String v) { self.items << "A:$v" }; static String getLabel(Box self) { 'gA' } }
class SB { static void setLabel(Box self, String v) { self.items << "B:$v" }; static String getLabel(Box self) { 'gB' } }
def b = new Box()
use(SA) { use(SB) { b.label = 'x'; println b.label } }
use(SB, SA) { b.label = 'y'; println b.label }
use(SA) { use(SB) { b.setLabel('z'); println b.getLabel() } }
println b.items
