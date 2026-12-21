import groovy.json.JsonSlurper

def text = '''{
  "name": "x",
  "count": ?
}'''
println 'parsing'
new JsonSlurper().parseText(text)
