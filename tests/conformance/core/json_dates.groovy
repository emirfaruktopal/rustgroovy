// java.util.Date and Calendar as JSON.
import groovy.json.JsonBuilder
import groovy.json.JsonGenerator
import groovy.json.JsonOutput

def attempt = { try { it() } catch (e) { "${e.class.name}: $e.message" } }
def date = new Date(1700000000123L)
def calendar = Calendar.getInstance(TimeZone.getTimeZone('Asia/Tokyo'))
calendar.time = date

println JsonOutput.toJson(date)
println JsonOutput.toJson(calendar)
println JsonOutput.toJson([at: date, all: [date, calendar], (date): 1])
println JsonOutput.toJson(new Date(-100000000000000L))
println new JsonBuilder([at: date])
class Event { String name; Date at }
println JsonOutput.toJson(new Event(name: 'x', at: date))

def options = { new JsonGenerator.Options() }
println options().dateFormat('yyyy-MM-dd').build().toJson([date, calendar])
println options().dateFormat('EEEE, d MMMM yyyy', Locale.US).build().toJson(date)
println options().dateFormat("yyyy 'é' \"").build().toJson(date)
println options().dateFormat('yyyy').dateFormat('MM').build().toJson(date)
println options().timezone('Europe/Berlin').build().toJson([date, calendar])
println options().timezone('GMT+3').dateFormat('HH:mm z').build().toJson(date)
println options().timezone('nowhere').build().toJson(date)
println options().addConverter(Date) { it.time }.build().toJson([date, calendar])
println options().excludeFieldsByType(Date).build().toJson(new Event(name: 'x', at: date))
println attempt { options().dateFormat('foo') }
println attempt { options().dateFormat(null) }
println attempt { options().timezone(null) }
