# Exercises for a class

For a SAM server where people open only their own projects. An administrator is the teacher; everybody else who may edit is the class.

## The teacher

1. Make the project the class starts from and, if you want SAM to compare, one with your answer.
2. In **File > Open Project**, choose **Exercises**, then **New**. Name the exercise and pick the project, and your answer if there is one. The class sees neither which project is behind an exercise nor that there is an answer.
3. **Results** lists who handed in and when, when their project finishes, and what differs from your answer: activities, relationships and lags, durations, constraints, calendars, activity types, resource assignments, progress, WBS and names. **Export to Excel** writes the class and every difference to a workbook.
4. **Stop Handing In** ends the exercise.

## Groups

**Groups** decides how the class works on an exercise:

- **Alone:** everybody has a copy of their own.
- **In groups:** a group has one copy. All of it can work in that copy at the same time, and one of them hands it in. Somebody in no group works alone. **Mix** makes the groups by chance.
- **Everybody:** the whole class has one copy.

The way stays once somebody has started; people can still change groups. **Who Did What**, in Results, lists each person's changes in the order they were saved.

Activities are matched by name, or by ID when the names differ.

## The students

**Start** makes a copy of their own to work in. **Hand In** hands in the version saved at that moment. They can go on working and hand in again until the teacher stops it.

## A server for one class

Set `SAM_CLASS` to the school and the course, with `|` between them, for example `SAM_CLASS=Riverside College | Project Planning`. Then

- the administrators are the teacher and the assistants. They open every project and can work in every student's schedule;
- a student shares work by link, by email or by phone only when the teacher ticks **Can Send Links**. Taking it back stops the links that were sent;
- students make projects of their own only when the teacher allows it;
- the parts for a company are off, such as approvals, crews and the client's page;
- prints, report pages and files say "Made in class at" with the school and the course. In a file it is a note in the project's notebook, not a lock.
