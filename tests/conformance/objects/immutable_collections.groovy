import groovy.transform.Immutable

@Immutable
class Team {
    String name
    List<String> members
    Map<String, Integer> scores
}

def members = ['Ada', 'Grace']
def scores = [Ada: 3, Grace: 5]
def team = new Team('compilers', members, scores)
members << 'Linus'
scores.Linus = 1
println team
println team.members.size()
println team == new Team(name: 'compilers', members: ['Ada', 'Grace'], scores: [Grace: 5, Ada: 3])

def refuse = { closure ->
    try {
        closure()
        println 'changed'
    } catch (e) {
        println "${e.class.name}: ${e.message}"
    }
}
refuse { team.members << 'Alan' }
refuse { team.members.clear() }
refuse { team.scores.Alan = 1 }
refuse { team.scores.remove('Ada') }
refuse { team.members = [] }
println team

println new Team(name: 'empty')
println new Team('nested', [], [:]).scores.isEmpty()
println team.members.collect { it.toUpperCase() } + team.scores.collect { k, v -> "$k=$v" }
