def log = new File('app.log')
log.text = 'started'
println log.text
log.delete()
println log.readLines()
