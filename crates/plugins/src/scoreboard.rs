use crate::Message;

pub struct Team {
    pub display: Message,
    pub prefix: Message,
    pub suffix: Message,
    pub color: Option<usize>,
    pub friendly_fire: bool,
    pub see_invisibles: bool,
    pub options: [usize;3],
}

pub struct Objective {
    pub criteria: String,
    pub display: Message,
    pub hearts: bool,
    pub read_only: bool,
    pub auto_update: bool,
}

pub trait Board {
    fn team_names(&self)->Vec<String>;
    fn team_settings(&self,name:&str)->Option<Team>;
    fn team_entries(&self,name:&str)->Vec<String>;
    fn entry_team(&self,entry:&str)->Option<String>;
    fn objectives_list(&self)->Vec<String>;
    fn objective_settings(&self,name:&str)->Option<Objective>;
    fn display_slot(&self,slot:usize)->Option<String>;
    fn entries(&self)->Vec<String>;
    fn points(&self,name:&str,entry:&str)->Option<i32>;
}

pub enum Change<'a>{
    Create,
    Show(u128),
    AddTeam(&'a str),
    RemoveTeam(&'a str),
    UpdateTeam(&'a str,&'a Team),
    Member(&'a str,&'a str,bool),
    AddObjective(&'a str,&'a str,Option<&'a Message>,Option<bool>),
    UpdateObjective(&'a str,&'a Objective),
    RemoveObjective(&'a str),
    Clear(usize),
    Display(&'a str,Option<usize>),
    SetScore(&'a str,&'a str,i32),
    Reset(&'a str,Option<&'a str>),
}

pub trait Scoreboards {
    fn board(&self,id:usize)->Option<&dyn Board>;
    fn change_board(&mut self,id:usize,action:Change<'_>)->bool;
}
