class Point {
    int x
}

def name = { closure ->
    try {
        closure()
    } catch (MissingPropertyException e) {
        println e.property
    }
}
name { new Point().y }
name { new Point().z = 1 }
name { new Point(w: 1) }
name { undefined }
name { 5.half }
name { [1, 2].half }
name { throw new MissingPropertyException('own message') }

new Point().y
